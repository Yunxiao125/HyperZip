(() => {
  'use strict';

  const LEVEL_NAMES = ['store', 'fastest', 'fast', 'normal', 'maximum', 'ultra'];
  const LEVEL_LABELS = ['Store (0)', 'Fastest (1)', 'Fast (3)', 'Normal (5)', 'Maximum (7)', 'Ultra (9)'];

  const TAB_META = {
    compress: {
      title: '压缩打包',
      subtitle: '支持 ZIP、7Z、TAR.ZST、GZ、BZ2、XZ、LZ4、Brotli、Lzip 全格式与 AES-256 加密分卷',
    },
    inspect: {
      title: '浏览与解压',
      subtitle: '免解压查看目录结构与校验信息，支持内存预览、智能解压与按需导出',
    },
    tools: {
      title: '转换 / 校验 / 修复',
      subtitle: '无损格式互转、完整性验证与损坏归档逐项抢救',
    },
    volume: {
      title: '分卷与哈希',
      subtitle: 'CRC32 / MD5 / SHA-256 / BLAKE3 单遍流式校验与 .part 分卷生成',
    },
    bench: {
      title: '算法基准测试',
      subtitle: '实时调用 Rust 多线程核心对比压缩速度、解压速度与体积压缩率',
    },
  };

  let compressFiles = [];
  let currentArchiveFile = null;
  let localArchiveInfo = null;
  let currentListing = null;

  const $ = (id) => document.getElementById(id);

  function fmtBytes(bytes) {
    if (!bytes || bytes <= 0) return '0 B';
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
    let val = bytes;
    let i = 0;
    while (val >= 1024 && i < units.length - 1) {
      val /= 1024;
      i++;
    }
    return i === 0 ? `${val} B` : `${val.toFixed(2)} ${units[i]}`;
  }

  function escapeHtml(str) {
    return String(str ?? '')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function setStatus(msg, busy = false) {
    const pill = $('engine-status');
    pill.textContent = busy ? '处理中...' : '就绪';
    pill.classList.toggle('busy', busy);
    $('activity-msg').textContent = msg;
  }

  function triggerDownload(blob, filename) {
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  }

  function parseDownloadFilename(resp, fallback) {
    const cd = resp.headers.get('content-disposition') || '';
    const match = cd.match(/filename="?([^";]+)"?/i);
    return match ? decodeURIComponent(match[1]) : fallback;
  }

  function parseJsonHeader(resp, name) {
    const raw = resp.headers.get(name);
    if (!raw) return null;
    try {
      return JSON.parse(decodeURIComponent(raw));
    } catch {
      return null;
    }
  }

  function showCard(el, html, variant = '') {
    el.className = `result-card ${variant}`.trim();
    el.innerHTML = html;
    el.classList.remove('hidden');
  }

  async function parseError(resp, fallback) {
    const text = await resp.text().catch(() => '');
    if (!text) return fallback || resp.statusText || '请求失败';
    try {
      const obj = JSON.parse(text);
      return obj.error || fallback || text;
    } catch {
      return text.slice(0, 200);
    }
  }

  async function persistPrefs(patch) {
    try {
      let resp;
      if (patch && patch.custom_logo) {
        resp = await fetch('/api/prefs', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(patch),
        });
      } else {
        const qs = new URLSearchParams();
        if (patch && patch.logo_mode) qs.set('logo_mode', patch.logo_mode);
        if (patch && patch.theme) qs.set('theme', patch.theme);
        if (patch && patch.custom_logo === '') qs.set('custom_logo', '');
        if (patch && typeof patch.default_extract_dir === 'string') {
          qs.set('default_extract_dir', patch.default_extract_dir);
        }
        resp = await fetch(`/api/prefs?${qs.toString()}`);
      }
      if (!resp.ok) throw new Error(await parseError(resp, '保存设置失败'));
      return await resp.json();
    } catch (err) {
      return null;
    }
  }

  let defaultExtractDir = localStorage.getItem('xzip-default-extract-dir') || '';

  function syncDefaultExtractDirUi() {
    const disp = $('default-extract-dir-display');
    const clearBtn = $('btn-clear-default-dir');
    if (disp) {
      if (defaultExtractDir) {
        disp.textContent = defaultExtractDir;
        disp.title = defaultExtractDir;
        disp.classList.remove('is-unset');
      } else {
        disp.textContent = '未设置（默认同级目录）';
        disp.title = '点击右侧「选择文件夹...」设置默认解压目录';
        disp.classList.add('is-unset');
      }
    }
    if (clearBtn) {
      clearBtn.classList.toggle('hidden', !defaultExtractDir);
    }
  }
  syncDefaultExtractDirUi();

  async function pickFolderNative(title = '选择解压目标文件夹') {
    const qs = new URLSearchParams();
    qs.set('title', title);
    if (defaultExtractDir) qs.set('initial', defaultExtractDir);
    const resp = await fetch(`/api/pick-folder?${qs.toString()}`);
    if (!resp.ok) throw new Error(await parseError(resp, '无法拉起文件夹选择框'));
    return await resp.json();
  }

  $('btn-pick-default-dir').addEventListener('click', async () => {
    const btn = $('btn-pick-default-dir');
    btn.disabled = true;
    setStatus('正在打开系统文件夹选择框...', true);
    try {
      const res = await pickFolderNative('选择默认解压文件夹');
      if (res && res.path) {
        defaultExtractDir = res.path;
        localStorage.setItem('xzip-default-extract-dir', defaultExtractDir);
        syncDefaultExtractDirUi();
        await persistPrefs({ default_extract_dir: defaultExtractDir });
        setStatus(`已设置默认解压目录：${defaultExtractDir}`);
      } else if (res && !res.supported) {
        showCard($('inspect-alert'), escapeHtml(res.reason || '当前环境不支持系统文件夹弹窗'), 'warn');
        setStatus(res.reason || '当前环境无图形界面文件夹弹窗');
      } else {
        setStatus('已取消选择默认解压目录');
      }
    } catch (err) {
      showCard($('inspect-alert'), `选择文件夹失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`选择文件夹失败：${err.message}`);
    } finally {
      btn.disabled = false;
    }
  });

  $('btn-clear-default-dir').addEventListener('click', async () => {
    defaultExtractDir = '';
    localStorage.removeItem('xzip-default-extract-dir');
    syncDefaultExtractDirUi();
    await persistPrefs({ default_extract_dir: '' });
    setStatus('已清除默认解压目录，将智能解压到当前同级目录');
  });

  // Theme toggle
  const savedTheme = localStorage.getItem('hyperzip-theme') || 'light';
  document.documentElement.dataset.theme = savedTheme;
  updateThemeButton();

  function updateThemeButton() {
    const isDark = document.documentElement.dataset.theme === 'dark';
    $('theme-label').textContent = isDark ? '浅色模式' : '深色模式';
  }

  $('theme-toggle').addEventListener('click', () => {
    const next = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
    document.documentElement.dataset.theme = next;
    localStorage.setItem('hyperzip-theme', next);
    updateThemeButton();
    persistPrefs({ theme: next });
  });

  // Logo switcher modal (pure / anime / girl / custom, live preview + Save button persisted to disk)
  const LOGO_MODES = {
    pure: { label: '切换 Logo · 纯净月夜', desc: '纯净月夜', elId: 'brand-logo-pure', src: '/logo.png' },
    anime: { label: '切换 Logo · 少女穿透', desc: '少女穿透', elId: 'brand-logo-anime', src: '/logo-anime.png' },
    girl: { label: '切换 Logo · 纯少女', desc: '纯少女', elId: 'brand-logo-girl', src: '/logo-girl.png' },
    custom: { label: '切换 Logo · 自定义', desc: '自定义图片', elId: 'brand-logo-custom', src: '' },
  };

  let savedLogoMode = localStorage.getItem('xzip-logo-mode') || 'pure';
  if (!LOGO_MODES[savedLogoMode]) savedLogoMode = 'pure';
  let savedCustomLogo = localStorage.getItem('xzip-logo-custom') || '';
  let pendingLogoMode = savedLogoMode;
  let pendingCustomLogo = savedCustomLogo;

  function syncCustomThumb(customSrc) {
    const customEl = $('brand-logo-custom');
    const thumb = $('logo-custom-thumb');
    const ph = $('logo-custom-placeholder');
    const desc = $('logo-custom-desc');
    if (customSrc) {
      if (customEl && customEl.src !== customSrc) customEl.src = customSrc;
      if (thumb) {
        thumb.src = customSrc;
        thumb.classList.remove('hidden');
      }
      if (ph) ph.classList.add('hidden');
      if (desc) desc.textContent = '已上传图片';
    } else {
      if (thumb) thumb.classList.add('hidden');
      if (ph) ph.classList.remove('hidden');
      if (desc) desc.textContent = '上传本地图片';
    }
  }

  function renderBrandLogo(mode, customOverride = pendingCustomLogo) {
    const customSrc = customOverride || '';
    const resolved = mode === 'custom' && !customSrc ? 'pure' : (LOGO_MODES[mode] ? mode : 'pure');
    syncCustomThumb(customSrc);
    Object.entries(LOGO_MODES).forEach(([k, info]) => {
      const el = $(info.elId);
      if (el) el.classList.toggle('is-hidden', k !== resolved);
    });
    document.querySelectorAll('#logo-grid .logo-option').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.logoMode === resolved);
    });
    return resolved;
  }

  function updateSidebarLogoLabel(mode) {
    const lbl = $('logo-label');
    if (lbl && LOGO_MODES[mode]) lbl.textContent = LOGO_MODES[mode].label;
  }

  savedLogoMode = renderBrandLogo(savedLogoMode, savedCustomLogo);
  updateSidebarLogoLabel(savedLogoMode);

  // Load persistent preferences from disk (survives desktop app restarts on random ports)
  fetch('/api/prefs')
    .then((r) => (r.ok ? r.json() : null))
    .then((prefs) => {
      if (!prefs) return;
      if (prefs.theme && (prefs.theme === 'light' || prefs.theme === 'dark')) {
        document.documentElement.dataset.theme = prefs.theme;
        localStorage.setItem('hyperzip-theme', prefs.theme);
        updateThemeButton();
      }
      if (typeof prefs.custom_logo === 'string' && prefs.custom_logo) {
        savedCustomLogo = prefs.custom_logo;
        pendingCustomLogo = prefs.custom_logo;
        localStorage.setItem('xzip-logo-custom', prefs.custom_logo);
      }
      if (prefs.logo_mode && LOGO_MODES[prefs.logo_mode]) {
        savedLogoMode = renderBrandLogo(prefs.logo_mode, savedCustomLogo);
        pendingLogoMode = savedLogoMode;
        localStorage.setItem('xzip-logo-mode', savedLogoMode);
        updateSidebarLogoLabel(savedLogoMode);
      }
      if (typeof prefs.default_extract_dir === 'string' && prefs.default_extract_dir.trim()) {
        defaultExtractDir = prefs.default_extract_dir.trim();
        localStorage.setItem('xzip-default-extract-dir', defaultExtractDir);
      } else {
        defaultExtractDir = '';
        localStorage.removeItem('xzip-default-extract-dir');
      }
      syncDefaultExtractDirUi();
    })
    .catch(() => {});

  function openLogoModal() {
    pendingLogoMode = savedLogoMode;
    pendingCustomLogo = savedCustomLogo;
    renderBrandLogo(pendingLogoMode, pendingCustomLogo);
    $('logo-modal').classList.remove('hidden');
  }

  function closeLogoModal(revert = true) {
    if (revert) {
      pendingLogoMode = savedLogoMode;
      pendingCustomLogo = savedCustomLogo;
      renderBrandLogo(savedLogoMode, savedCustomLogo);
    }
    $('logo-modal').classList.add('hidden');
  }

  $('logo-open-btn').addEventListener('click', openLogoModal);
  $('logo-close-btn').addEventListener('click', () => closeLogoModal(true));
  $('logo-cancel-btn').addEventListener('click', () => closeLogoModal(true));
  $('logo-modal').addEventListener('click', (e) => {
    if (e.target === $('logo-modal')) closeLogoModal(true);
  });

  document.querySelectorAll('#logo-grid .logo-option').forEach((btn) => {
    btn.addEventListener('click', () => {
      const mode = btn.dataset.logoMode;
      if (mode === 'custom' && !pendingCustomLogo) {
        $('logo-file-input').click();
        return;
      }
      pendingLogoMode = mode;
      renderBrandLogo(pendingLogoMode, pendingCustomLogo);
    });
  });

  $('logo-upload-trigger').addEventListener('click', () => {
    $('logo-file-input').click();
  });

  $('logo-file-input').addEventListener('change', (e) => {
    const file = e.target.files && e.target.files[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      const img = new Image();
      img.onload = () => {
        const size = 256;
        const canvas = document.createElement('canvas');
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext('2d');
        const side = Math.min(img.width, img.height);
        const sx = (img.width - side) / 2;
        const sy = (img.height - side) / 2;
        ctx.drawImage(img, sx, sy, side, side, 0, 0, size, size);
        try {
          pendingCustomLogo = canvas.toDataURL('image/png');
          pendingLogoMode = 'custom';
          renderBrandLogo('custom', pendingCustomLogo);
        } catch (err) {
          setStatus(`读取图片失败：${err.message}`);
        }
      };
      img.src = reader.result;
    };
    reader.readAsDataURL(file);
    e.target.value = '';
  });

  $('logo-save-btn').addEventListener('click', async () => {
    const btn = $('logo-save-btn');
    btn.disabled = true;
    savedCustomLogo = pendingCustomLogo;
    savedLogoMode = renderBrandLogo(pendingLogoMode, savedCustomLogo);
    localStorage.setItem('xzip-logo-mode', savedLogoMode);
    if (savedCustomLogo) {
      localStorage.setItem('xzip-logo-custom', savedCustomLogo);
    }
    updateSidebarLogoLabel(savedLogoMode);
    await persistPrefs({
      logo_mode: savedLogoMode,
      custom_logo: savedCustomLogo || '',
    });
    btn.disabled = false;
    $('logo-modal').classList.add('hidden');
    setStatus(`已保存 Logo：${LOGO_MODES[savedLogoMode].desc}`);
  });

  $('logo-download-btn').addEventListener('click', () => {
    const mode = pendingLogoMode;
    const info = LOGO_MODES[mode] || LOGO_MODES.pure;
    const imgEl = $(info.elId);
    if (!imgEl || !imgEl.complete || !imgEl.naturalWidth) {
      setStatus('当前图标尚未加载完成');
      return;
    }
    const canvas = document.createElement('canvas');
    canvas.width = imgEl.naturalWidth;
    canvas.height = imgEl.naturalHeight;
    canvas.getContext('2d').drawImage(imgEl, 0, 0);
    canvas.toBlob((blob) => {
      if (blob) {
        triggerDownload(blob, `xZip-logo-${mode}.png`);
        setStatus(`已下载图标：xZip-logo-${mode}.png`);
      }
    }, 'image/png');
  });

  // Tab switching
  document.querySelectorAll('.nav-item').forEach((btn) => {
    btn.addEventListener('click', () => {
      const tab = btn.dataset.tab;
      document.querySelectorAll('.nav-item').forEach((b) => {
        b.classList.toggle('active', b === btn);
        b.setAttribute('aria-selected', String(b === btn));
      });
      document.querySelectorAll('.tab-panel').forEach((panel) => {
        panel.classList.toggle('active', panel.id === `tab-${tab}`);
      });
      $('page-title').textContent = TAB_META[tab].title;
      $('page-subtitle').textContent = TAB_META[tab].subtitle;
    });
  });

  // System info
  fetch('/api/info')
    .then((r) => r.json())
    .then((info) => {
      $('cpu-info').textContent = `${info.cpu_threads} 线程 · ${info.formats.length} 种格式`;
    })
    .catch(() => {
      $('cpu-info').textContent = '本地引擎离线';
    });

  // Check if Desktop app was launched with a local archive (Open With / right-click)
  fetch('/api/initial-archive')
    .then((r) => r.json())
    .then((init) => {
      if (init && init.has_file) {
        localArchiveInfo = init;
        currentArchiveFile = null;
        $('inspect-filename').textContent = init.filename || init.path;
        $('nav-inspect').click();
        loadArchiveListing();
      }
    })
    .catch(() => {});

  // ---------- TAB 1: COMPRESS ----------
  const formatSel = $('compress-format');
  const levelRange = $('compress-level');

  function syncCompressOptions() {
    const f = formatSel.value;
    $('zip-method-group').classList.toggle('hidden', f !== 'zip');
    $('comment-group').classList.toggle('hidden', f !== 'zip');
    $('encrypt-headers-group').classList.toggle('hidden', f !== 'seven_z' && f !== 'rar');
    $('password-group').classList.toggle('hidden', f !== 'zip' && f !== 'seven_z' && f !== 'rar');
  }
  formatSel.addEventListener('change', syncCompressOptions);
  syncCompressOptions();

  levelRange.addEventListener('input', () => {
    $('compress-level-label').textContent = LEVEL_LABELS[Number(levelRange.value)] || 'Normal (5)';
  });

  function renderCompressFiles() {
    const list = $('compress-file-list');
    list.innerHTML = '';
    compressFiles.forEach((f, idx) => {
      const li = document.createElement('li');
      li.className = 'file-item';
      li.innerHTML = `
        <span class="file-item-name" title="${escapeHtml(f.name)}">${escapeHtml(f.name)}</span>
        <span class="file-item-meta">
          <span>${fmtBytes(f.size)}</span>
          <button type="button" class="file-remove" data-idx="${idx}" title="移除">&times;</button>
        </span>
      `;
      list.appendChild(li);
    });
    list.querySelectorAll('.file-remove').forEach((btn) => {
      btn.addEventListener('click', () => {
        compressFiles.splice(Number(btn.dataset.idx), 1);
        renderCompressFiles();
      });
    });
  }

  function addCompressFiles(fileList) {
    for (const f of fileList) {
      compressFiles.push(f);
    }
    if (compressFiles.length === 1 && $('compress-output-name').value === 'archive') {
      const base = compressFiles[0].name.replace(/\.[^.]+$/, '') || 'archive';
      $('compress-output-name').value = base;
    }
    renderCompressFiles();
  }

  const dropzone = $('compress-dropzone');
  const fileInput = $('compress-file-input');
  $('compress-browse-btn').addEventListener('click', (e) => {
    e.stopPropagation();
    fileInput.click();
  });
  dropzone.addEventListener('click', () => fileInput.click());
  fileInput.addEventListener('change', () => {
    addCompressFiles(fileInput.files);
    fileInput.value = '';
  });
  ['dragenter', 'dragover'].forEach((ev) => {
    dropzone.addEventListener(ev, (e) => {
      e.preventDefault();
      dropzone.classList.add('dragover');
    });
  });
  ['dragleave', 'drop'].forEach((ev) => {
    dropzone.addEventListener(ev, (e) => {
      e.preventDefault();
      dropzone.classList.remove('dragover');
    });
  });
  dropzone.addEventListener('drop', (e) => {
    if (e.dataTransfer?.files?.length) addCompressFiles(e.dataTransfer.files);
  });
  $('compress-clear-files').addEventListener('click', () => {
    compressFiles = [];
    renderCompressFiles();
    $('compress-result').classList.add('hidden');
  });

  $('btn-compress-run').addEventListener('click', async () => {
    const resEl = $('compress-result');
    if (compressFiles.length === 0) {
      showCard(resEl, '请先拖放或选择至少一个文件。', 'error');
      return;
    }
    const singleCodecs = new Set(['zst', 'gz', 'xz', 'lz4', 'br', 'bz2']);
    if (singleCodecs.has(formatSel.value) && compressFiles.length > 1) {
      showCard(resEl, `单文件格式 ${formatSel.value.toUpperCase()} 一次仅支持 1 个文件；多文件请改用 TAR.${formatSel.value.toUpperCase()}、ZIP 或 7Z。`, 'error');
      return;
    }

    const fd = new FormData();
    compressFiles.forEach((f) => fd.append('files', f, f.name));
    fd.append('format', formatSel.value);
    fd.append('level', LEVEL_NAMES[Number(levelRange.value)]);
    fd.append('zip_method', $('compress-zip-method').value);
    fd.append('output_name', $('compress-output-name').value.trim() || 'archive');
    fd.append('password', $('compress-password').value);
    fd.append('encrypt_headers', String($('compress-encrypt-headers').checked));
    fd.append('split_size', $('compress-split').value.trim());
    fd.append('exclude_patterns', $('compress-excludes').value.trim());
    fd.append('comment', $('compress-comment').value.trim());

    setStatus(`正在使用 ${formatSel.value.toUpperCase()} 压缩 ${compressFiles.length} 个文件...`, true);
    $('btn-compress-run').disabled = true;

    try {
      const resp = await fetch('/api/compress', { method: 'POST', body: fd });
      if (!resp.ok) {
        throw new Error(await parseError(resp, '操作失败'));
      }
      const report = parseJsonHeader(resp, 'x-hyperzip-report');
      const blob = await resp.blob();
      const fname = parseDownloadFilename(resp, 'archive.zip');
      triggerDownload(blob, fname);

      if (report) {
        showCard(
          resEl,
          `<strong>压缩完成：${escapeHtml(fname)}</strong>
           <div class="stat-grid">
             <div class="stat-box"><div class="stat-label">原始大小</div><div class="stat-value">${fmtBytes(report.original_bytes)}</div></div>
             <div class="stat-box"><div class="stat-label">压缩后</div><div class="stat-value">${fmtBytes(report.compressed_bytes)}</div></div>
             <div class="stat-box"><div class="stat-label">体积占比</div><div class="stat-value">${report.ratio_percent.toFixed(1)}%</div></div>
             <div class="stat-box"><div class="stat-label">处理速度</div><div class="stat-value">${report.speed_mb_s.toFixed(1)} MB/s</div></div>
             <div class="stat-box"><div class="stat-label">耗时</div><div class="stat-value">${report.elapsed_ms} ms</div></div>
           </div>`,
          'success'
        );
        setStatus(`压缩成功：${fname} (${fmtBytes(report.original_bytes)} → ${fmtBytes(report.compressed_bytes)})`);
      }
    } catch (err) {
      showCard(resEl, `错误：${escapeHtml(err.message)}`, 'error');
      setStatus(`压缩失败：${err.message}`);
    } finally {
      $('btn-compress-run').disabled = false;
    }
  });

  // ---------- TAB 2: CLASSIC EXPLORER-STYLE INSPECT & EXTRACT ----------
  const FOLDER_SVG = '<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" stroke="none"><path d="M10 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-8l-2-2z"/></svg>';
  const UP_SVG = '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 14 4 9 9 4"/><path d="M20 20v-7a4 4 0 0 0-4-4H4"/></svg>';
  const FILE_SVG = '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>';

  let currentDir = '';
  let sortKey = 'name';
  let sortAsc = true;
  let selectedPaths = new Set();

  function inferTypeLabel(name, isDir) {
    if (isDir) return '文件夹';
    const dot = name.lastIndexOf('.');
    if (dot === -1 || dot === name.length - 1) return '文件';
    const ext = name.slice(dot + 1).toLowerCase();
    const map = {
      txt: '文本文件', md: 'Markdown', json: 'JSON 文件', xml: 'XML 文件',
      csv: 'CSV 表格', log: '日志文件', pdf: 'PDF 文档', ipynb: 'IPYNB 文件',
      doc: 'Word 文档', docx: 'Word 文档', xls: 'Excel 表格', xlsx: 'Excel 表格',
      ppt: 'PPT 演示', pptx: 'PPT 演示',
      png: 'PNG 图片', jpg: 'JPG 图片', jpeg: 'JPG 图片', gif: 'GIF 图片', webp: 'WebP 图片', svg: 'SVG 矢量图', ico: '图标文件',
      mp4: 'MP4 视频', mkv: 'MKV 视频', webm: 'WebM 视频', mov: 'MOV 视频',
      mp3: 'MP3 音频', wav: 'WAV 音频', flac: 'FLAC 音频',
      rs: 'Rust 源码', py: 'Python 脚本', js: 'JS 脚本', ts: 'TS 脚本', html: 'HTML 网页', css: 'CSS 样式',
      zip: 'ZIP 压缩包', '7z': '7Z 压缩包', rar: 'RAR 压缩包', tar: 'TAR 归档', gz: 'GZ 压缩包', zst: 'ZST 压缩包',
      exe: '可执行程序', dll: '动态链接库',
    };
    return map[ext] || `${ext.toUpperCase()} 文件`;
  }

  function updateRibbonState() {
    const hasArchive = Boolean(currentListing);
    const hasSelection = selectedPaths.size > 0;
    const isLocalZip = Boolean(localArchiveInfo && currentListing && currentListing.format === 'zip');

    $('btn-inspect-reload').disabled = !(currentArchiveFile || localArchiveInfo);
    $('btn-inspect-test').disabled = !hasArchive;
    $('btn-extract-selected').disabled = !hasArchive;
    $('btn-extract-to').disabled = !hasArchive;
    $('btn-ribbon-preview').disabled = !hasArchive;
    $('btn-ribbon-delete').disabled = !(isLocalZip && hasSelection);
    $('btn-dir-up').disabled = !currentDir;
  }

  function updateAddressBar() {
    if (!currentListing) {
      $('inspect-filename').textContent = '未加载压缩包 — 点击「打开」或拖入 ZIP / 7Z / RAR / TAR.*';
      return;
    }
    const baseName = localArchiveInfo
      ? (localArchiveInfo.filename || localArchiveInfo.path)
      : (currentArchiveFile ? currentArchiveFile.name : 'archive');
    const dirPart = currentDir ? ` \\ ${currentDir.replace(/\/+$/, '').replace(/\//g, ' \\ ')}` : '';
    const sizeText = currentListing.total_uncompressed > 0
      ? ` — 解包大小 ${fmtBytes(currentListing.total_uncompressed)}`
      : '';
    $('inspect-filename').textContent = `${baseName}${dirPart}${sizeText}`;
  }

  function updateStatusBar() {
    if (!currentListing) {
      $('explorer-status-left').textContent = '就绪 · 支持 ZIP / 7Z / RAR / TAR.* 等 18 种格式';
      return;
    }
    const selInfo = selectedPaths.size > 0 ? `  ·  已选 ${selectedPaths.size} 项` : '';
    $('explorer-status-left').textContent =
      `大小: ${fmtBytes(currentListing.archive_size)}  共 ${currentListing.file_count} 个文件  ${currentListing.dir_count} 个文件夹  压缩率 ${currentListing.ratio_percent.toFixed(1)}%${selInfo}`;
  }

  const inspectInput = $('inspect-file-input');
  $('inspect-browse-btn').addEventListener('click', () => inspectInput.click());
  inspectInput.addEventListener('change', () => {
    if (inspectInput.files.length > 0) {
      currentArchiveFile = inspectInput.files[0];
      localArchiveInfo = null;
      currentDir = '';
      selectedPaths.clear();
      $('inspect-filename').textContent = currentArchiveFile.name;
      loadArchiveListing();
    }
  });

  // Ribbon shortcuts
  $('btn-ribbon-add').addEventListener('click', () => $('nav-compress').click());
  $('btn-ribbon-tools').addEventListener('click', () => $('nav-tools').click());
  $('btn-inspect-reload').addEventListener('click', () => {
    if (currentArchiveFile || localArchiveInfo) loadArchiveListing();
  });
  $('btn-dir-up').addEventListener('click', () => goParentDir());
  $('inspect-search').addEventListener('input', () => {
    selectedPaths.clear();
    renderInspectTable();
  });
  $('inspect-password').addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && (currentArchiveFile || localArchiveInfo)) {
      loadArchiveListing();
    }
  });

  function goParentDir() {
    if (!currentDir) return;
    const trimmed = currentDir.replace(/\/+$/, '');
    const idx = trimmed.lastIndexOf('/');
    currentDir = idx === -1 ? '' : `${trimmed.slice(0, idx)}/`;
    selectedPaths.clear();
    $('inspect-select-all').checked = false;
    updateAddressBar();
    updateRibbonState();
    renderInspectTable();
  }

  // Drag & drop archive directly onto Explorer
  const explorerDrop = $('explorer-dropzone');
  ['dragenter', 'dragover'].forEach((ev) => {
    explorerDrop.addEventListener(ev, (e) => {
      e.preventDefault();
      explorerDrop.classList.add('dragover');
    });
  });
  ['dragleave', 'drop'].forEach((ev) => {
    explorerDrop.addEventListener(ev, (e) => {
      e.preventDefault();
      explorerDrop.classList.remove('dragover');
    });
  });
  explorerDrop.addEventListener('drop', (e) => {
    if (e.dataTransfer?.files?.length) {
      currentArchiveFile = e.dataTransfer.files[0];
      localArchiveInfo = null;
      currentDir = '';
      selectedPaths.clear();
      loadArchiveListing();
    }
  });

  // Sortable table headers
  document.querySelectorAll('.explorer-table th.sortable').forEach((th) => {
    th.addEventListener('click', () => {
      const k = th.dataset.sort;
      if (sortKey === k) {
        sortAsc = !sortAsc;
      } else {
        sortKey = k;
        sortAsc = true;
      }
      renderInspectTable();
    });
  });

  // Keyboard navigation
  document.addEventListener('keydown', (e) => {
    if (!$('tab-inspect').classList.contains('active')) return;
    const tag = (document.activeElement?.tagName || '').toLowerCase();
    if (tag === 'input' || tag === 'textarea' || tag === 'select') return;
    if (e.key === 'Backspace' && currentDir) {
      e.preventDefault();
      goParentDir();
    }
  });

  async function loadArchiveListing() {
    if (!currentArchiveFile && !localArchiveInfo) return;
    const alertEl = $('inspect-alert');
    alertEl.classList.add('hidden');
    $('preview-drawer').classList.add('hidden');
    const displayName = localArchiveInfo ? (localArchiveInfo.filename || localArchiveInfo.path) : currentArchiveFile.name;
    setStatus(`正在读取归档目录：${displayName}`, true);

    try {
      let resp;
      if (localArchiveInfo) {
        resp = await fetch('/api/local-inspect', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ password: $('inspect-password').value }),
        });
      } else {
        const fd = new FormData();
        fd.append('file', currentArchiveFile, currentArchiveFile.name);
        fd.append('password', $('inspect-password').value);
        resp = await fetch('/api/inspect', { method: 'POST', body: fd });
      }
      if (!resp.ok) throw new Error(await parseError(resp, '无法解析压缩包'));
      const data = await resp.json();
      currentListing = data;
      selectedPaths.clear();
      $('inspect-select-all').checked = false;

      const meta = $('inspect-meta');
      meta.innerHTML = `
        <span class="chip">${escapeHtml(data.format_name)}</span>
        ${data.encrypted ? '<span class="chip lock">AES 加密</span>' : ''}
        ${data.comment ? `<span class="chip" title="${escapeHtml(data.comment)}">注释</span>` : ''}
      `;

      updateAddressBar();
      updateStatusBar();
      updateRibbonState();
      renderInspectTable();
      setStatus(`已加载 ${data.entry_count} 条记录 (${data.format_name})`);
    } catch (err) {
      showCard(alertEl, `读取失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`读取失败：${err.message}`);
    }
  }

  function buildCurrentFolderItems() {
    if (!currentListing) return [];
    const q = $('inspect-search').value.trim().toLowerCase();
    if (q) {
      // Search mode: flat list across entire archive
      return currentListing.entries
        .filter((e) => e.path.toLowerCase().includes(q))
        .map((e) => ({
          displayName: e.path.replace(/\/+$/, ''),
          fullPath: e.path,
          isDir: e.is_dir,
          size: e.size,
          compressed: e.compressed_size,
          ratio: e.ratio_percent,
          modified: e.modified || '—',
          typeLabel: inferTypeLabel(e.path, e.is_dir),
          encrypted: e.encrypted,
        }));
    }

    // Hierarchical folder view matching classic Explorer UX
    const prefix = currentDir;
    const folders = new Map();
    const files = [];

    for (const e of currentListing.entries) {
      const clean = e.path.replace(/^\/+/, '');
      if (!clean.startsWith(prefix)) continue;
      const rest = clean.slice(prefix.length);
      if (!rest) continue;

      const slashIdx = rest.indexOf('/');
      if (slashIdx !== -1) {
        const folderName = rest.slice(0, slashIdx);
        const folderPath = `${prefix}${folderName}/`;
        if (!folders.has(folderName)) {
          folders.set(folderName, {
            displayName: folderName,
            fullPath: folderPath,
            isDir: true,
            size: 0,
            compressed: 0,
            ratio: 0,
            modified: e.modified || '—',
            typeLabel: '文件夹',
            encrypted: false,
          });
        }
        const fObj = folders.get(folderName);
        if (!e.is_dir) {
          fObj.size += e.size || 0;
          fObj.compressed += e.compressed_size || 0;
          if (fObj.size > 0 && fObj.compressed > 0) {
            fObj.ratio = (fObj.compressed / fObj.size) * 100;
          }
        }
      } else if (e.is_dir) {
        const folderName = rest.replace(/\/+$/, '');
        if (folderName && !folders.has(folderName)) {
          folders.set(folderName, {
            displayName: folderName,
            fullPath: `${prefix}${folderName}/`,
            isDir: true,
            size: 0,
            compressed: 0,
            ratio: 0,
            modified: e.modified || '—',
            typeLabel: '文件夹',
            encrypted: false,
          });
        }
      } else {
        files.push({
          displayName: rest,
          fullPath: e.path,
          isDir: false,
          size: e.size,
          compressed: e.compressed_size,
          ratio: e.ratio_percent,
          modified: e.modified || '—',
          typeLabel: inferTypeLabel(rest, false),
          encrypted: e.encrypted,
        });
      }
    }

    const items = [...folders.values(), ...files];
    items.sort((a, b) => {
      if (a.isDir !== b.isDir) return a.isDir ? -1 : 1;
      let cmp = 0;
      if (sortKey === 'name') cmp = a.displayName.localeCompare(b.displayName, 'zh-CN');
      else if (sortKey === 'size') cmp = a.size - b.size;
      else if (sortKey === 'compressed') cmp = a.compressed - b.compressed;
      else if (sortKey === 'type') cmp = a.typeLabel.localeCompare(b.typeLabel, 'zh-CN');
      else if (sortKey === 'modified') cmp = (a.modified || '').localeCompare(b.modified || '');
      return sortAsc ? cmp : -cmp;
    });
    return items;
  }

  function renderInspectTable() {
    const tbody = $('inspect-tbody');
    if (!currentListing) return;

    const q = $('inspect-search').value.trim();
    const items = buildCurrentFolderItems();
    const rowsHtml = [];

    if (!q && currentDir) {
      rowsHtml.push(`
        <tr class="row-up" data-action="up">
          <td class="col-check"></td>
          <td colspan="6"><span class="name-cell"><span class="row-icon up">${UP_SVG}</span><span>.. (上级目录)</span></span></td>
        </tr>
      `);
    }

    if (items.length === 0 && !currentDir) {
      tbody.innerHTML = '<tr class="empty-row"><td colspan="7">没有匹配的条目。</td></tr>';
      updateRibbonState();
      updateStatusBar();
      return;
    }

    for (const item of items) {
      const checked = selectedPaths.has(item.fullPath);
      const lockMark = item.encrypted ? '[锁] ' : '';
      rowsHtml.push(`
        <tr class="${checked ? 'selected-row' : ''}" data-path="${escapeHtml(item.fullPath)}" data-dir="${item.isDir ? '1' : '0'}">
          <td class="col-check">
            <input type="checkbox" class="entry-check" value="${escapeHtml(item.fullPath)}" ${checked ? 'checked' : ''} />
          </td>
          <td>
            <span class="name-cell">
              <span class="row-icon ${item.isDir ? 'folder' : 'file'}">${item.isDir ? FOLDER_SVG : FILE_SVG}</span>
              <span title="${escapeHtml(item.fullPath)}">${lockMark}${escapeHtml(item.displayName)}</span>
            </span>
          </td>
          <td class="num">${item.size > 0 ? fmtBytes(item.size) : (item.isDir ? '—' : '0 B')}</td>
          <td class="num">${item.compressed > 0 ? fmtBytes(item.compressed) : '—'}</td>
          <td>${escapeHtml(item.typeLabel)}</td>
          <td class="mono">${escapeHtml(item.modified)}</td>
          <td class="num">${item.size > 0 && item.compressed > 0 ? `${item.ratio.toFixed(1)}%` : '—'}</td>
        </tr>
      `);
    }

    tbody.innerHTML = rowsHtml.join('');

    const upRow = tbody.querySelector('.row-up');
    if (upRow) {
      upRow.addEventListener('dblclick', goParentDir);
      upRow.addEventListener('click', (e) => {
        if (e.detail === 1) goParentDir();
      });
    }

    tbody.querySelectorAll('tr[data-path]').forEach((tr) => {
      const path = tr.dataset.path;
      const isDir = tr.dataset.dir === '1';
      const cb = tr.querySelector('.entry-check');

      cb.addEventListener('change', (e) => {
        if (e.target.checked) selectedPaths.add(path);
        else selectedPaths.delete(path);
        tr.classList.toggle('selected-row', e.target.checked);
        updateRibbonState();
        updateStatusBar();
      });

      tr.addEventListener('dblclick', () => {
        if (isDir) {
          currentDir = path.endsWith('/') ? path : `${path}/`;
          selectedPaths.clear();
          $('inspect-select-all').checked = false;
          updateAddressBar();
          updateRibbonState();
          renderInspectTable();
        } else {
          previewEntry(path);
        }
      });

      tr.addEventListener('click', (e) => {
        if (e.target.tagName === 'INPUT') return;
        cb.checked = !cb.checked;
        if (cb.checked) selectedPaths.add(path);
        else selectedPaths.delete(path);
        tr.classList.toggle('selected-row', cb.checked);
        updateRibbonState();
        updateStatusBar();
      });
    });

    updateRibbonState();
    updateStatusBar();
  }

  $('inspect-select-all').addEventListener('change', (e) => {
    const checked = e.target.checked;
    document.querySelectorAll('.entry-check').forEach((cb) => {
      cb.checked = checked;
      if (checked) selectedPaths.add(cb.value);
      else selectedPaths.delete(cb.value);
      cb.closest('tr')?.classList.toggle('selected-row', checked);
    });
    updateRibbonState();
    updateStatusBar();
  });

  $('btn-ribbon-preview').addEventListener('click', () => {
    const firstFile = Array.from(selectedPaths).find((p) => !p.endsWith('/'))
      || currentListing?.entries.find((e) => !e.is_dir)?.path;
    if (firstFile) previewEntry(firstFile);
  });

  async function previewEntry(entryPath) {
    if (!currentArchiveFile && !localArchiveInfo) return;
    setStatus(`正在内存预览：${entryPath}`, true);

    try {
      let resp;
      if (localArchiveInfo) {
        resp = await fetch('/api/local-preview', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ entry: entryPath, password: $('inspect-password').value }),
        });
      } else {
        const fd = new FormData();
        fd.append('file', currentArchiveFile, currentArchiveFile.name);
        fd.append('entry', entryPath);
        fd.append('password', $('inspect-password').value);
        resp = await fetch('/api/preview', { method: 'POST', body: fd });
      }
      if (!resp.ok) throw new Error(await parseError(resp, '预览失败'));
      const data = await resp.json();

      $('preview-title').textContent = data.entry_path;
      $('preview-meta').textContent = `${fmtBytes(data.size)} · ${data.mime_type}${data.truncated ? ' · 已截断预览' : ''}`;
      const body = $('preview-body');
      if (data.kind === 'image' && data.base64_content) {
        body.innerHTML = `<img class="preview-img" src="data:${escapeHtml(data.mime_type)};base64,${data.base64_content}" alt="${escapeHtml(data.entry_path)}" />`;
      } else {
        body.innerHTML = `<pre class="preview-pre">${escapeHtml(data.text_content || '(空文件)')}</pre>`;
      }
      $('preview-drawer').classList.remove('hidden');
      setStatus(`预览就绪：${entryPath}`);
    } catch (err) {
      showCard($('inspect-alert'), `预览失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`预览失败：${err.message}`);
    }
  }

  $('preview-close').addEventListener('click', () => $('preview-drawer').classList.add('hidden'));

  $('btn-inspect-test').addEventListener('click', async () => {
    if (!currentArchiveFile && !localArchiveInfo) return;
    const displayName = localArchiveInfo ? (localArchiveInfo.filename || localArchiveInfo.path) : currentArchiveFile.name;
    setStatus(`正在校验完整性：${displayName}`, true);

    try {
      let resp;
      if (localArchiveInfo) {
        resp = await fetch('/api/local-test', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ password: $('inspect-password').value }),
        });
      } else {
        const fd = new FormData();
        fd.append('file', currentArchiveFile, currentArchiveFile.name);
        fd.append('password', $('inspect-password').value);
        resp = await fetch('/api/test', { method: 'POST', body: fd });
      }
      if (!resp.ok) throw new Error(await parseError(resp, '校验请求失败'));
      const data = await resp.json();
      if (data.ok) {
        showCard(
          $('inspect-alert'),
          `<strong>校验通过！</strong> 共检查 ${data.entries_checked} 条记录，累计验证 ${fmtBytes(data.bytes_verified)}，无损坏。`,
          'success'
        );
        setStatus(`完整性校验通过 (${data.entries_checked} 条)`);
      } else {
        showCard(
          $('inspect-alert'),
          `<strong>发现 ${data.errors.length} 处错误：</strong><pre class="preview-pre mt-md">${escapeHtml(data.errors.join('\n'))}</pre>`,
          'error'
        );
        setStatus(`校验发现 ${data.errors.length} 个错误`);
      }
    } catch (err) {
      showCard($('inspect-alert'), `校验出错：${escapeHtml(err.message)}`, 'error');
      setStatus(`校验出错：${err.message}`);
    }
  });

  async function runExtract(destDir = null, forceDownload = false) {
    if (!currentArchiveFile && !localArchiveInfo) return;
    const selected = Array.from(selectedPaths);
    const resolvedDir = destDir || defaultExtractDir || null;

    try {
      if (localArchiveInfo) {
        setStatus(
          selected.length > 0 ? `正在解压所选 ${selected.length} 项...` : '正在智能解压...',
          true
        );
        const resp = await fetch('/api/local-extract', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            password: $('inspect-password').value,
            selected,
            dest_dir: resolvedDir,
          }),
        });
        if (!resp.ok) throw new Error(await parseError(resp, '解压失败'));
        const rep = await resp.json();
        showCard(
          $('inspect-alert'),
          `<strong>解压完成！</strong> 已提取 ${rep.files_extracted} 个文件（${fmtBytes(rep.total_bytes)}）到：<br/><code>${escapeHtml(rep.output_dir)}</code>`,
          'success'
        );
        setStatus(`解压完成 -> ${rep.output_dir}`);
      } else if (resolvedDir && !forceDownload) {
        setStatus(
          selected.length > 0 ? `正在解压所选 ${selected.length} 项到 ${resolvedDir}...` : `正在解压到 ${resolvedDir}...`,
          true
        );
        const fd = new FormData();
        fd.append('file', currentArchiveFile, currentArchiveFile.name);
        fd.append('password', $('inspect-password').value);
        fd.append('selected', JSON.stringify(selected));
        fd.append('dest_dir', resolvedDir);
        const resp = await fetch('/api/extract-to-dir', { method: 'POST', body: fd });
        if (!resp.ok) throw new Error(await parseError(resp, '解压失败'));
        const rep = await resp.json();
        showCard(
          $('inspect-alert'),
          `<strong>解压完成！</strong> 已提取 ${rep.files_extracted} 个文件（${fmtBytes(rep.total_bytes)}）到：<br/><code>${escapeHtml(rep.output_dir)}</code>`,
          'success'
        );
        setStatus(`解压完成 -> ${rep.output_dir}`);
      } else {
        setStatus(
          selected.length > 0 ? `正在导出所选 ${selected.length} 项...` : '正在完整解压并打包下载...',
          true
        );
        const fd = new FormData();
        fd.append('file', currentArchiveFile, currentArchiveFile.name);
        fd.append('password', $('inspect-password').value);
        fd.append('selected', JSON.stringify(selected));
        const resp = await fetch('/api/extract-download', { method: 'POST', body: fd });
        if (!resp.ok) throw new Error(await parseError(resp, '解压导出失败'));
        const blob = await resp.blob();
        const fname = parseDownloadFilename(resp, 'extracted.zip');
        triggerDownload(blob, fname);
        showCard($('inspect-alert'), `已安全解压并导出：<strong>${escapeHtml(fname)}</strong>`, 'success');
        setStatus(`导出完成：${fname}`);
      }
    } catch (err) {
      showCard($('inspect-alert'), `解压失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`解压失败：${err.message}`);
    }
  }

  $('btn-extract-selected').addEventListener('click', async () => {
    if (defaultExtractDir) {
      await runExtract(defaultExtractDir);
      return;
    }
    if (localArchiveInfo) {
      await runExtract(null);
      return;
    }
    setStatus('正在打开系统文件夹选择框...', true);
    try {
      const res = await pickFolderNative('选择解压目标文件夹');
      if (res && res.path) {
        await runExtract(res.path);
      } else if (res && !res.supported) {
        await runExtract(null, true);
      } else {
        setStatus('已取消解压');
      }
    } catch {
      await runExtract(null, true);
    }
  });

  $('btn-extract-to').addEventListener('click', async () => {
    setStatus('正在打开系统文件夹选择框...', true);
    try {
      const res = await pickFolderNative('选择要解压到的目标文件夹');
      if (res && res.path) {
        await runExtract(res.path);
      } else if (res && !res.supported) {
        if (localArchiveInfo) {
          showCard($('inspect-alert'), escapeHtml(res.reason || '当前环境不支持系统文件夹选择框'), 'warn');
          setStatus(res.reason || '当前环境无文件夹选择框');
        } else {
          await runExtract(null, true);
        }
      } else {
        setStatus('已取消选择解压目录');
      }
    } catch (err) {
      showCard($('inspect-alert'), `拉起文件夹选择框失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`拉起文件夹选择框失败：${err.message}`);
    }
  });

  $('btn-ribbon-delete').addEventListener('click', async () => {
    if (!localArchiveInfo || selectedPaths.size === 0) return;
    if (!window.confirm(`确定要从压缩包中删除选中的 ${selectedPaths.size} 项吗？此操作会直接修改原 ZIP 文件。`)) return;
    try {
      const resp = await fetch('/api/local-delete', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ entries: Array.from(selectedPaths) }),
      });
      if (!resp.ok) throw new Error(await parseError(resp, '删除失败'));
      const data = await resp.json();
      setStatus(`已删除 ${data.removed} 项`);
      await loadArchiveListing();
    } catch (err) {
      showCard($('inspect-alert'), `删除失败：${escapeHtml(err.message)}`, 'error');
    }
  });

  // ---------- TAB 3: CONVERT & REPAIR ----------
  $('btn-convert-run').addEventListener('click', async () => {
    const file = $('convert-file').files[0];
    const resEl = $('convert-result');
    if (!file) {
      showCard(resEl, '请先选择要转换的源压缩包。', 'error');
      return;
    }
    const fd = new FormData();
    fd.append('file', file, file.name);
    fd.append('target_format', $('convert-format').value);
    fd.append('level', $('convert-level').value);
    fd.append('input_password', $('convert-in-pw').value);
    fd.append('output_password', $('convert-out-pw').value);

    setStatus(`正在转换 ${file.name}...`, true);
    $('btn-convert-run').disabled = true;
    try {
      const resp = await fetch('/api/convert', { method: 'POST', body: fd });
      if (!resp.ok) {
        const err = await resp.json().catch(() => ({ error: resp.statusText }));
        throw new Error(err.error || '转换失败');
      }
      const report = parseJsonHeader(resp, 'x-hyperzip-report');
      const blob = await resp.blob();
      const fname = parseDownloadFilename(resp, 'converted.tar.zst');
      triggerDownload(blob, fname);
      showCard(
        resEl,
        `<strong>转换成功：${escapeHtml(fname)}</strong>` +
          (report
            ? `<div class="stat-grid">
                 <div class="stat-box"><div class="stat-label">源文件</div><div class="stat-value">${fmtBytes(file.size)}</div></div>
                 <div class="stat-box"><div class="stat-label">新文件</div><div class="stat-value">${fmtBytes(report.compressed_bytes)}</div></div>
                 <div class="stat-box"><div class="stat-label">耗时</div><div class="stat-value">${report.elapsed_ms} ms</div></div>
               </div>`
            : ''),
        'success'
      );
      setStatus(`格式转换完成：${fname}`);
    } catch (err) {
      showCard(resEl, `转换失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`转换失败：${err.message}`);
    } finally {
      $('btn-convert-run').disabled = false;
    }
  });

  $('btn-repair-run').addEventListener('click', async () => {
    const file = $('repair-file').files[0];
    const resEl = $('repair-result');
    if (!file) {
      showCard(resEl, '请先选择待修复的压缩包。', 'error');
      return;
    }
    const fd = new FormData();
    fd.append('file', file, file.name);
    fd.append('password', $('repair-pw').value);

    setStatus(`正在扫描抢救 ${file.name}...`, true);
    $('btn-repair-run').disabled = true;
    try {
      const resp = await fetch('/api/repair', { method: 'POST', body: fd });
      if (!resp.ok) {
        const err = await resp.json().catch(() => ({ error: resp.statusText }));
        throw new Error(err.error || '修复失败');
      }
      const report = parseJsonHeader(resp, 'x-hyperzip-report');
      const blob = await resp.blob();
      const fname = parseDownloadFilename(resp, 'repaired.zip');
      triggerDownload(blob, fname);
      showCard(
        resEl,
        `<strong>抢救完成：${escapeHtml(fname)}</strong>` +
          (report
            ? `<div class="stat-grid">
                 <div class="stat-box"><div class="stat-label">成功抢救</div><div class="stat-value">${report.entries_salvaged}</div></div>
                 <div class="stat-box"><div class="stat-label">无法读取</div><div class="stat-value">${report.entries_failed}</div></div>
               </div>` +
              (report.details.length
                ? `<pre class="preview-pre mt-md">${escapeHtml(report.details.join('\n'))}</pre>`
                : '')
            : ''),
        report && report.entries_failed > 0 ? 'warn' : 'success'
      );
      setStatus(`修复完成：${fname}`);
    } catch (err) {
      showCard(resEl, `修复失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`修复失败：${err.message}`);
    } finally {
      $('btn-repair-run').disabled = false;
    }
  });

  // ---------- TAB 4: HASH & SPLIT ----------
  $('btn-hash-run').addEventListener('click', async () => {
    const file = $('hash-file').files[0];
    const resEl = $('hash-result');
    if (!file) {
      showCard(resEl, '请先选择要计算哈希的文件。', 'error');
      return;
    }
    const fd = new FormData();
    fd.append('file', file, file.name);
    setStatus(`正在计算哈希：${file.name}`, true);
    try {
      const resp = await fetch('/api/hash', { method: 'POST', body: fd });
      const data = await resp.json();
      if (!resp.ok) throw new Error(data.error || '计算失败');

      const expected = $('hash-expected').value.trim().toLowerCase();
      let compareHtml = '';
      let variant = 'success';
      if (expected) {
        const matched = [data.crc32, data.md5, data.sha256, data.blake3].some(
          (v) => v.toLowerCase() === expected
        );
        compareHtml = matched
          ? '<p><strong>核对结果：校验值完全匹配！</strong></p>'
          : '<p style="color:var(--danger)"><strong>核对结果：校验值不匹配！</strong></p>';
        if (!matched) variant = 'error';
      }

      const rows = [
        ['CRC32', data.crc32],
        ['MD5', data.md5],
        ['SHA-256', data.sha256],
        ['BLAKE3', data.blake3],
      ]
        .map(
          ([k, v]) => `
          <div class="hash-row">
            <span class="hash-name">${k}</span>
            <span class="hash-val" title="${v}">${v}</span>
            <button type="button" class="btn btn-ghost btn-sm copy-btn" data-copy="${v}">复制</button>
          </div>`
        )
        .join('');

      showCard(resEl, `${compareHtml}${rows}`, variant);
      resEl.querySelectorAll('.copy-btn').forEach((btn) => {
        btn.addEventListener('click', () => {
          navigator.clipboard?.writeText(btn.dataset.copy);
          btn.textContent = '已复制';
          setTimeout(() => (btn.textContent = '复制'), 1200);
        });
      });
      setStatus(`哈希计算完成：${file.name} (${fmtBytes(data.size)})`);
    } catch (err) {
      showCard(resEl, `计算失败：${escapeHtml(err.message)}`, 'error');
    }
  });

  $('btn-split-run').addEventListener('click', async () => {
    const file = $('split-file').files[0];
    const resEl = $('split-result');
    if (!file) {
      showCard(resEl, '请先选择要分卷的文件。', 'error');
      return;
    }
    const fd = new FormData();
    fd.append('file', file, file.name);
    fd.append('part_size', $('split-size').value.trim() || '1MB');
    setStatus(`正在分卷：${file.name}`, true);
    try {
      const resp = await fetch('/api/split', { method: 'POST', body: fd });
      if (!resp.ok) {
        const err = await resp.json().catch(() => ({ error: resp.statusText }));
        throw new Error(err.error || '分卷失败');
      }
      const manifest = parseJsonHeader(resp, 'x-hyperzip-report');
      const blob = await resp.blob();
      const fname = parseDownloadFilename(resp, `${file.name}.volumes.zip`);
      triggerDownload(blob, fname);
      showCard(
        resEl,
        `<strong>分卷打包完成：${escapeHtml(fname)}</strong>` +
          (manifest
            ? `<div class="stat-grid">
                 <div class="stat-box"><div class="stat-label">分卷数</div><div class="stat-value">${manifest.part_count}</div></div>
                 <div class="stat-box"><div class="stat-label">总大小</div><div class="stat-value">${fmtBytes(manifest.total_size)}</div></div>
                 <div class="stat-box"><div class="stat-label">单卷上限</div><div class="stat-value">${fmtBytes(manifest.part_size)}</div></div>
               </div>`
            : ''),
        'success'
      );
      setStatus(`分卷完成：共 ${manifest?.part_count ?? '?'} 卷`);
    } catch (err) {
      showCard(resEl, `分卷失败：${escapeHtml(err.message)}`, 'error');
    }
  });

  // ---------- TAB 5: BENCHMARK ----------
  function renderBarChart(containerId, rows, getter, fmt, cls = '') {
    const el = $(containerId);
    const maxVal = Math.max(...rows.map(getter), 0.001);
    el.innerHTML = rows
      .map((r) => {
        const val = getter(r);
        const pct = Math.max((val / maxVal) * 100, 2);
        return `
          <div class="bar-row">
            <span class="bar-label" title="${escapeHtml(r.algorithm)}">${escapeHtml(r.algorithm)}</span>
            <div class="bar-track"><div class="bar-fill ${cls}" style="width:${pct.toFixed(1)}%"></div></div>
            <span class="bar-val">${fmt(val)}</span>
          </div>`;
      })
      .join('');
  }

  $('btn-bench-run').addEventListener('click', async () => {
    const sizeMb = Number($('bench-size').value) || 4;
    const btn = $('btn-bench-run');
    btn.disabled = true;
    setStatus(`正在执行 ${sizeMb} MiB 实时多算法基准测试...`, true);

    try {
      const resp = await fetch(`/api/bench?size_mb=${sizeMb}`);
      const data = await resp.json();
      if (!resp.ok) throw new Error(data.error || '基准测试失败');

      $('bench-charts').classList.remove('hidden');
      renderBarChart('chart-compress-speed', data.results, (r) => r.compress_mb_s, (v) => `${v.toFixed(0)} MB/s`);
      renderBarChart('chart-decompress-speed', data.results, (r) => r.decompress_mb_s, (v) => `${v.toFixed(0)} MB/s`, 'alt');
      renderBarChart('chart-ratio', data.results, (r) => r.ratio_percent, (v) => `${v.toFixed(1)}%`, 'ratio');

      $('bench-tbody').innerHTML = data.results
        .map(
          (r) => `
          <tr>
            <td><strong>${escapeHtml(r.algorithm)}</strong></td>
            <td class="mono">${escapeHtml(r.level)}</td>
            <td class="num">${fmtBytes(r.output_bytes)}</td>
            <td class="num">${r.ratio_percent.toFixed(2)}%</td>
            <td class="num">${r.compress_ms.toFixed(1)} ms</td>
            <td class="num">${r.decompress_ms.toFixed(1)} ms</td>
            <td class="num">${r.compress_mb_s.toFixed(1)} MB/s</td>
            <td class="num">${r.decompress_mb_s.toFixed(1)} MB/s</td>
          </tr>`
        )
        .join('');

      setStatus(`基准测试完成 (${data.dataset_name}, ${data.cpu_threads} 线程)`);
    } catch (err) {
      setStatus(`基准测试失败：${err.message}`);
    } finally {
      btn.disabled = false;
    }
  });
})();
