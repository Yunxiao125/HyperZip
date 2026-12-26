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
    $('encrypt-headers-group').classList.toggle('hidden', f !== 'seven_z');
    $('password-group').classList.toggle('hidden', f !== 'zip' && f !== 'seven_z');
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

  // ---------- TAB 2: INSPECT & EXTRACT ----------
  const inspectInput = $('inspect-file-input');
  $('inspect-browse-btn').addEventListener('click', () => inspectInput.click());
  inspectInput.addEventListener('change', () => {
    if (inspectInput.files.length > 0) {
      currentArchiveFile = inspectInput.files[0];
      localArchiveInfo = null;
      $('inspect-filename').textContent = currentArchiveFile.name;
      loadArchiveListing();
    }
  });
  $('btn-inspect-reload').addEventListener('click', () => {
    if (currentArchiveFile || localArchiveInfo) loadArchiveListing();
  });
  $('inspect-search').addEventListener('input', renderInspectTable);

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
      const data = await resp.json();
      if (!resp.ok) throw new Error(data.error || '无法解析压缩包');
      currentListing = data;

      const meta = $('inspect-meta');
      meta.innerHTML = `
        <span class="chip">${escapeHtml(data.format_name)}</span>
        <span class="chip">${data.file_count} 文件 / ${data.dir_count} 目录</span>
        <span class="chip">包大小 ${fmtBytes(data.archive_size)}</span>
        <span class="chip">原始 ${fmtBytes(data.total_uncompressed)}</span>
        <span class="chip">占比 ${data.ratio_percent.toFixed(1)}%</span>
        ${data.encrypted ? '<span class="chip lock">AES 加密</span>' : ''}
        ${data.comment ? `<span class="chip">注释：${escapeHtml(data.comment)}</span>` : ''}
      `;
      meta.classList.remove('hidden');

      $('btn-inspect-test').disabled = false;
      $('btn-extract-selected').disabled = false;
      renderInspectTable();
      setStatus(`已加载 ${data.entry_count} 条记录 (${data.format_name})`);
    } catch (err) {
      showCard(alertEl, `读取失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`读取失败：${err.message}`);
    }
  }

  function renderInspectTable() {
    const tbody = $('inspect-tbody');
    if (!currentListing) return;
    const q = $('inspect-search').value.trim().toLowerCase();
    const rows = currentListing.entries.filter((e) => !q || e.path.toLowerCase().includes(q));

    if (rows.length === 0) {
      tbody.innerHTML = '<tr class="empty-row"><td colspan="8">没有匹配的条目。</td></tr>';
      return;
    }

    tbody.innerHTML = rows
      .map(
        (e) => `
        <tr>
          <td class="col-check">
            ${e.is_dir ? '' : `<input type="checkbox" class="entry-check" value="${escapeHtml(e.path)}" />`}
          </td>
          <td class="entry-path ${e.is_dir ? 'entry-dir' : ''}">${e.encrypted ? '[锁] ' : ''}${escapeHtml(e.path)}</td>
          <td class="num">${e.is_dir ? '—' : fmtBytes(e.size)}</td>
          <td class="num">${e.is_dir || !e.compressed_size ? '—' : fmtBytes(e.compressed_size)}</td>
          <td class="num">${e.is_dir || !e.size || !e.compressed_size ? '—' : `${e.ratio_percent.toFixed(1)}%`}</td>
          <td class="mono">${e.crc32 ? escapeHtml(e.crc32) : '—'}</td>
          <td>${escapeHtml(e.method)}</td>
          <td class="col-actions">
            ${e.is_dir ? '' : `<button type="button" class="btn btn-ghost btn-sm btn-preview" data-entry="${escapeHtml(e.path)}">预览</button>`}
          </td>
        </tr>`
      )
      .join('');

    tbody.querySelectorAll('.btn-preview').forEach((btn) => {
      btn.addEventListener('click', () => previewEntry(btn.dataset.entry));
    });
  }

  $('inspect-select-all').addEventListener('change', (e) => {
    document.querySelectorAll('.entry-check').forEach((cb) => {
      cb.checked = e.target.checked;
    });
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
      const data = await resp.json();
      if (!resp.ok) throw new Error(data.error || '预览失败');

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
      const data = await resp.json();
      if (!resp.ok) throw new Error(data.error || '校验请求失败');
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

  $('btn-extract-selected').addEventListener('click', async () => {
    if (!currentArchiveFile && !localArchiveInfo) return;
    const selected = Array.from(document.querySelectorAll('.entry-check:checked')).map((c) => c.value);

    try {
      if (localArchiveInfo) {
        setStatus(
          selected.length > 0 ? `正在原地解压所选 ${selected.length} 个文件...` : '正在智能解压到原目录...',
          true
        );
        const resp = await fetch('/api/local-extract', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ password: $('inspect-password').value, selected }),
        });
        const rep = await resp.json();
        if (!resp.ok) throw new Error(rep.error || '解压失败');
        showCard(
          $('inspect-alert'),
          `<strong>解压完成！</strong> 已提取 ${rep.files_extracted} 个文件（${fmtBytes(rep.total_bytes)}）到：<br/><code>${escapeHtml(rep.output_dir)}</code>`,
          'success'
        );
        setStatus(`解压完成 -> ${rep.output_dir}`);
      } else {
        setStatus(
          selected.length > 0 ? `正在导出所选 ${selected.length} 个文件...` : '正在完整解压并打包下载...',
          true
        );
        const fd = new FormData();
        fd.append('file', currentArchiveFile, currentArchiveFile.name);
        fd.append('password', $('inspect-password').value);
        fd.append('selected', JSON.stringify(selected));
        const resp = await fetch('/api/extract-download', { method: 'POST', body: fd });
        if (!resp.ok) {
          const err = await resp.json().catch(() => ({ error: resp.statusText }));
          throw new Error(err.error || '解压导出失败');
        }
        const blob = await resp.blob();
        const fname = parseDownloadFilename(resp, 'extracted.zip');
        triggerDownload(blob, fname);
        showCard($('inspect-alert'), `已安全解压并导出：<strong>${escapeHtml(fname)}</strong>`, 'success');
        setStatus(`导出完成：${fname}`);
      }
    } catch (err) {
      showCard($('inspect-alert'), `导出失败：${escapeHtml(err.message)}`, 'error');
      setStatus(`导出失败：${err.message}`);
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
