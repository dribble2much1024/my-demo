const $ = (s) => document.querySelector(s);
const invoke = window.__TAURI__.core.invoke;

let state = { tree: [], current: null, editing: false, dirty: false };
let headingSeq = 0;

function toast(msg, ms = 2600) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.add('show');
  clearTimeout(t._h);
  t._h = setTimeout(() => t.classList.remove('show'), ms);
}

function esc(s) {
  return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
}

/* ---------------- Markdown ---------------- */
function inline(s, dir) {
  s = esc(s);
  s = s.replace(/`([^`]+)`/g, '<code>$1</code>');
  s = s.replace(/!\[([^\]]*)\]\(([^)\s]+)\)/g, (m, alt, src) => {
    if (/^https?:/i.test(src)) return `<img alt="${alt}" src="${src}">`;
    const p = src.startsWith('/') ? src.slice(1) : (dir ? dir + '/' + src : src);
    return `<img alt="${alt}" data-asset="${p}">`;
  });
  s = s.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noreferrer">$1</a>');
  s = s.replace(/\[\[([^\]]+)\]\]/g, '<span class="wikilink" data-name="$1">$1</span>');
  s = s.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  s = s.replace(/(^|[^*])\*([^*\n]+)\*/g, '$1<em>$2</em>');
  s = s.replace(/~~([^~]+)~~/g, '<del>$1</del>');
  return s;
}

function renderDoc(text, filePath) {
  let fm = null;
  let body = text.replace(/\r\n/g, '\n');
  const m = /^---\n([\s\S]*?)\n---\n?/.exec(body);
  if (m) {
    fm = m[1];
    body = body.slice(m[0].length);
  }
  let head = '';
  if (fm) {
    const chips = [];
    for (const line of fm.split('\n')) {
      const kv = /^(\w[\w-]*):\s*(.*)$/.exec(line.trim());
      if (!kv) continue;
      const [, k, v] = kv;
      if (!v) continue;
      if (k === 'created' || k === 'updated') continue;
      let val = v.replace(/^\[|\]$/g, '');
      const parts = val.split(',').map((s) => s.trim()).filter(Boolean);
      if (parts.length > 3) val = parts.slice(0, 3).join(', ') + ' 等 ' + parts.length + ' 项';
      chips.push(`<span><b>${esc(k)}</b> ${esc(val)}</span>`);
    }
    if (chips.length) head = `<div class="fm">${chips.join('')}</div>`;
  }
  headingSeq = 0;
  return head + renderMd(body, filePath);
}

function renderMd(text, filePath) {
  const dir = filePath.split('/').slice(0, -1).join('/');
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  const out = [];
  let i = 0;
  while (i < lines.length) {
    let line = lines[i];
    if (/^```/.test(line)) {
      const lang = line.slice(3).trim();
      const buf = [];
      i++;
      while (i < lines.length && !/^```/.test(lines[i])) buf.push(lines[i++]);
      i++;
      out.push(`<pre><code data-lang="${esc(lang)}">${esc(buf.join('\n'))}</code></pre>`);
      continue;
    }
    if (/^\s*$/.test(line)) { i++; continue; }
    let m = /^(#{1,6})\s+(.*)$/.exec(line);
    if (m) {
      const lvl = m[1].length;
      const id = 'h' + (headingSeq++);
      out.push(`<h${lvl} id="${id}">${inline(m[2], dir)}</h${lvl}>`);
      i++;
      continue;
    }
    if (/^\s*([-*_])\s*\1\s*\1[\s\-*_]*$/.test(line)) { out.push('<hr>'); i++; continue; }
    if (/^>\s?/.test(line)) {
      const buf = [];
      while (i < lines.length && /^>\s?/.test(lines[i])) buf.push(lines[i++].replace(/^>\s?/, ''));
      out.push(`<blockquote>${renderMd(buf.join('\n'), filePath)}</blockquote>`);
      continue;
    }
    if (/^\s*\|.*\|\s*$/.test(line) && i + 1 < lines.length && /^\s*\|[\s:|-]+\|\s*$/.test(lines[i + 1])) {
      const rows = [];
      while (i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i])) rows.push(lines[i++]);
      const cells = (r) => r.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map((c) => c.trim());
      const head = cells(rows[0]);
      const body = rows.slice(2).map(cells);
      out.push('<table><thead><tr>' + head.map((h) => `<th>${inline(h, dir)}</th>`).join('') +
        '</tr></thead><tbody>' + body.map((r) => '<tr>' + r.map((c) => `<td>${inline(c, dir)}</td>`).join('') + '</tr>').join('') +
        '</tbody></table>');
      continue;
    }
    if (/^\s*([-*+]|\d+\.)\s+/.test(line)) {
      const ordered = /^\s*\d+\./.test(line);
      const items = [];
      while (i < lines.length && /^\s*([-*+]|\d+\.)\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*([-*+]|\d+\.)\s+/, ''));
        i++;
      }
      const tag = ordered ? 'ol' : 'ul';
      out.push(`<${tag}>` + items.map((t) => `<li>${inline(t, dir)}</li>`).join('') + `</${tag}>`);
      continue;
    }
    const buf = [line];
    i++;
    while (i < lines.length && !/^\s*$/.test(lines[i]) && !/^(#{1,6}\s|```|>|\s*[-*+]\s|\s*\d+\.\s|\s*\|)/.test(lines[i])) {
      buf.push(lines[i++]);
    }
    out.push(`<p>${inline(buf.join('\n'), dir).replace(/\n/g, '<br>')}</p>`);
  }
  return out.join('\n');
}

function hydrateImages(container) {
  container.querySelectorAll('img[data-asset]').forEach(async (img) => {
    const rel = img.getAttribute('data-asset');
    try {
      const url = await invoke('read_asset', { path: rel });
      img.src = url;
      img.style.opacity = '1';
    } catch (e) {
      img.alt = (img.alt || '') + '（图片加载失败）';
    }
  });
}

function buildOutline(docEl) {
  const ol = $('#outline');
  ol.innerHTML = '';
  const hs = docEl.querySelectorAll('h2,h3');
  if (!hs.length) {
    ol.innerHTML = '<li style="cursor:default;color:var(--text-mute)">（无标题）</li>';
    return;
  }
  hs.forEach((h) => {
    const li = document.createElement('li');
    li.textContent = h.textContent;
    if (h.tagName === 'H3') li.classList.add('lvl3');
    li.onclick = () => h.scrollIntoView({ block: 'start', behavior: 'smooth' });
    ol.appendChild(li);
  });
}

/* ---------------- 侧边栏 ---------------- */
function renderTree() {
  const side = $('#tree');
  side.innerHTML = '';
  state.tree.forEach((vault) => {
    const wrap = document.createElement('div');
    wrap.className = 'vault' + (vault.name === 'wiki' ? '' : ' closed');
    const title = document.createElement('div');
    title.className = 'vault-title';
    title.innerHTML = `<span class="caret">▾</span><span>${esc(vault.name)}</span>`;
    title.onclick = () => wrap.classList.toggle('closed');
    const body = document.createElement('div');
    body.className = 'vault-body';
    (vault.children || []).forEach((n) => body.appendChild(nodeEl(n, vault.name)));
    wrap.appendChild(title);
    wrap.appendChild(body);
    side.appendChild(wrap);
  });
  markActive(false);
}

function expandTo(el) {
  let cur = el.parentElement;
  while (cur && cur.id !== 'side') {
    if (cur.classList.contains('children')) cur.classList.remove('hide');
    if (cur.classList.contains('vault')) cur.classList.remove('closed');
    cur = cur.parentElement;
  }
}

function markActive(scroll) {
  const p = state.current && state.current.path;
  document.querySelectorAll('.node.active').forEach((n) => n.classList.remove('active'));
  const t = $('#curTitle');
  if (t) {
    t.textContent = p ? p.split('/').pop().replace(/\.md$/i, '') : '未打开文章';
    t.title = p || '';
    t.classList.toggle('on', !!p);
  }
  if (!p) return null;
  const el = document.querySelector(`.node[data-path="${p.replace(/"/g, '\\"')}"]`);
  if (!el) return null;
  el.classList.add('active');
  expandTo(el);
  if (scroll) el.scrollIntoView({ block: 'nearest' });
  return el;
}

function locateCurrent() {
  if (!state.current || !state.current.path) return toast('还没有打开任何文章');
  const el = markActive(false);
  if (!el) return toast('目录树里没找到这篇：' + state.current.path);
  el.scrollIntoView({ block: 'center', behavior: 'smooth' });
  el.classList.remove('flash');
  void el.offsetWidth;
  el.classList.add('flash');
  setTimeout(() => el.classList.remove('flash'), 1600);
}

function nodeEl(node, vaultName) {
  if (node.type === 'dir') {
    const box = document.createElement('div');
    const el = document.createElement('div');
    el.className = 'node dir';
    el.textContent = '📁 ' + node.name;
    const kids = document.createElement('div');
    kids.className = 'children hide';
    (node.children || []).forEach((c) => kids.appendChild(nodeEl(c, vaultName)));
    el.onclick = (e) => { e.stopPropagation(); kids.classList.toggle('hide'); };
    box.appendChild(el); box.appendChild(kids);
    return box;
  }
  const el = document.createElement('div');
  el.className = 'node file';
  el.textContent = '📄 ' + node.name.replace(/\.md$/, '');
  el.dataset.path = node.path;
  el.onclick = () => openFile(node.path);
  return el;
}

/* ---------------- 打开 / 编辑 ---------------- */
async function openFile(p, isBack) {
  if (state.dirty && !(await askConfirm('当前笔记有未保存修改，确定离开？'))) return;
  let j;
  try {
    j = await invoke('read_doc', { path: p });
  } catch (e) {
    return toast(String(e));
  }
  state.current = { path: p, content: j.content };
  state.editing = false; state.dirty = false;
  markActive(true);

  $('#main').innerHTML = `
    <div class="doc-head">
      <span class="path">${esc(p)}</span>
      <button id="btnEdit">编辑</button>
      <button id="btnDel">删除</button>
    </div>
    <div class="doc" id="doc">${renderDoc(j.content, p)}</div>`;
  const docEl = $('#doc');
  hydrateImages(docEl);
  buildOutline(docEl);
  bindDocEvents(p);
  setView(() => openFile(p, true), isBack);
}

function bindDocEvents(p) {
  const main = $('#main');
  main.querySelectorAll('.wikilink').forEach((w) => {
    w.onclick = () => {
      const name = w.dataset.name.split('|')[0].split('/').pop();
      const hit = document.querySelector(`.node[data-path$="${name}.md"]`);
      if (hit) { hit.scrollIntoView({ block: 'center' }); openFile(hit.dataset.path); }
      else toast('未找到：' + name);
    };
  });
  const be = main.querySelector('#btnEdit');
  if (be) be.onclick = () => enterEdit(p);
  const bd = main.querySelector('#btnDel');
  if (bd) bd.onclick = async () => {
    if (!(await askConfirm('删除这篇笔记？将移入回收站（.quarkwiki/trash），可手动还原。'))) return;
    try {
      await invoke('delete_doc', { path: p });
    } catch (e) {
      return toast(String(e));
    }
    toast('已移入回收站：' + p);
    await loadTree();
    state.current = null;
    markActive(false);
    $('#outline').innerHTML = '';
    $('#main').innerHTML = '<div class="empty"><h2>已删除</h2></div>';
  };
}

function enterEdit(p) {
  state.editing = true;
  $('#main').innerHTML = `
    <div class="doc-head">
      <span class="path">${esc(p)}</span>
      <span class="badge" id="dirtyTag" style="display:none">未保存</span>
      <button id="btnCancel">取消</button>
      <button id="btnSave" class="primary">保存</button>
    </div>
    <textarea class="editor" id="ed"></textarea>`;
  const ed = $('#ed');
  ed.value = state.current.content;
  ed.focus();
  ed.oninput = () => {
    state.dirty = true;
    $('#dirtyTag').style.display = '';
  };
  ed.onkeydown = (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 's') { e.preventDefault(); save(); }
  };
  $('#btnCancel').onclick = async () => { if (!state.dirty || await askConfirm('放弃未保存的修改？')) { state.dirty = false; openFile(p); } };
  $('#btnSave').onclick = save;

  async function save() {
    const content = ed.value;
    try {
      await invoke('save_doc', { path: p, content });
    } catch (e) {
      return toast('保存失败：' + String(e));
    }
    state.current.content = content;
    state.dirty = false;
    toast('已保存到本地缓存，记得「推送」到网盘');
    openFile(p);
  }
}

/* ---------------- 视图栈 ---------------- */
let currentRenderer = null;
let navStack = [];

function setView(renderer, isBack) {
  if (!isBack) {
    if (!currentRenderer) currentRenderer = () => showHome(true);
    navStack.push(currentRenderer);
    if (navStack.length > 30) navStack.shift();
  }
  currentRenderer = renderer;
  updateBack();
}

function updateBack() {
  const b = $('#btnBack');
  if (b) b.style.display = navStack.length ? '' : 'none';
}

function goBack() {
  const prev = navStack.pop();
  if (!prev) return;
  currentRenderer = prev;
  prev();
  updateBack();
}

/* ---------------- 搜索 ---------------- */
async function doSearch(isBack) {
  const q = $('#q').value.trim();
  if (!q) { renderTree(); showHome(); return; }
  let hits = [];
  try {
    hits = await invoke('search', { q });
  } catch (e) {
    return toast(String(e));
  }
  $('#main').innerHTML = `<div class="hits"><h2 style="margin-top:0">搜索「${esc(q)}」 · ${hits.length} 个结果</h2>` +
    (hits.length ? hits.map((h) => {
      const tag = h.rank >= 4 ? '路径匹配' : h.rank >= 2 ? '文件名匹配' : '';
      return `<div class="hit" data-path="${esc(h.path)}">
        <div class="p">${esc(h.path)}</div>
        <div class="s">${h.snippet ? esc(h.snippet) : '<span style="opacity:.65">' + tag + '</span>'}</div>
      </div>`;
    }).join('') : '<p style="color:#9ca3af">没有匹配的笔记</p>') + '</div>';
  document.querySelectorAll('.hit').forEach((el) => {
    el.onclick = () => openFile(el.dataset.path);
  });
  setView(() => doSearch(true), isBack);
}

/* ---------------- 关键词召回（提炼） ---------------- */
const recallSelected = new Set();
let recallState = { q: '', hits: [] };

function recallView(isBack) {
  $('#outline').innerHTML = '';
  $('#main').innerHTML = `
    <div class="recall">
      <div class="recall-bar">
        <input id="recallQ" class="recall-input" placeholder="输入关键词，空格分隔，如：redis 缓存">
        <button id="btnRunRecall" class="primary">召回</button>
      </div>
      <div id="recallResults" class="recall-results"></div>
      <div class="digest-bar">
        <span id="digestStat" class="digest-stat">已选 0 篇</span>
        <button id="btnDigest" class="primary" disabled>提炼</button>
      </div>
      <div id="digestOut" class="digest-out" style="display:none"></div>
    </div>`;
  $('#btnRunRecall').onclick = runRecall;
  $('#btnDigest').onclick = runDigest;
  const inp = $('#recallQ');
  inp.value = recallState.q || '';
  inp.onkeydown = (e) => { if (e.key === 'Enter') runRecall(); };
  renderRecallResults();
  updateDigestStat();
  setView(() => recallView(true), isBack);
}

async function runRecall() {
  const q = $('#recallQ').value.trim();
  if (!q) { recallState = { q: '', hits: [] }; renderRecallResults(); return; }
  let hits = [];
  try {
    hits = await invoke('recall_docs', { q });
  } catch (e) {
    return toast(String(e));
  }
  recallState = { q, hits };
  renderRecallResults();
}

function renderRecallResults() {
  const box = $('#recallResults');
  if (!box) return;
  const q = recallState.q;
  const hits = recallState.hits || [];
  if (!q) { box.innerHTML = ''; updateDigestStat(); return; }
  if (!hits.length) {
    box.innerHTML = '<p class="recall-empty">没有匹配的文章，试试减少关键词</p>';
    return;
  }
  box.innerHTML = `<div class="recall-sum">召回「${esc(q)}」 · ${hits.length} 篇</div>` +
    hits.map((h) => {
      const checked = recallSelected.has(h.path) ? 'checked' : '';
      const tags = (h.matched || []).map((t) => `<span class="pill">${esc(t)}</span>`).join('');
      const snips = (h.snippets || []).map((s) => `<div class="snip">…${esc(s)}</div>`).join('');
      return `<div class="rcard">
        <label class="rc-head">
          <input type="checkbox" class="rc-check" data-path="${esc(h.path)}" ${checked}>
          <span class="rc-title">${esc(h.title)}</span>
          <span class="rc-score">${Number(h.score).toFixed(1)}</span>
        </label>
        <div class="rc-path">${esc(h.path)}</div>
        <div class="rc-tags">${tags}</div>
        <div class="rc-snips">${snips}</div>
      </div>`;
    }).join('');
  box.querySelectorAll('.rc-check').forEach((cb) => {
    cb.onchange = () => {
      if (cb.checked) recallSelected.add(cb.dataset.path);
      else recallSelected.delete(cb.dataset.path);
      updateDigestStat();
    };
  });
  updateDigestStat();
}

/* ---------------- 提炼：估算 / 流式 / 保存 ---------------- */
let digestText = '';
let digestRunning = false;
let digestStopping = false;
let digestErrEvent = false;

function selectedPaths() {
  return (recallState.hits || []).map((h) => h.path).filter((p) => recallSelected.has(p));
}

async function updateDigestStat() {
  const stat = $('#digestStat');
  const btn = $('#btnDigest');
  if (!stat || !btn) return;
  const paths = selectedPaths();
  if (!paths.length) {
    stat.textContent = '已选 0 篇';
    btn.disabled = true;
    return;
  }
  btn.disabled = false;
  try {
    const e = await invoke('digest_estimate', { paths });
    stat.textContent = `已选 ${e.used} 篇 · 约 ${e.chars} 字 · 预计 ${e.estTokens} tokens`;
  } catch (err) {
    stat.textContent = `已选 ${paths.length} 篇`;
  }
}

function ensureLiveUI() {
  const out = $('#digestOut');
  if (!out) return;
  out.style.display = '';
  if (!document.getElementById('digestLive')) {
    out.innerHTML = `<div class="digest-bar">
        <span id="digestLiveStat" class="digest-stat">准备中…</span>
        <button id="btnDigestStop">停止</button>
      </div>
      <pre class="digest-live" id="digestLive"></pre>`;
    const b = $('#btnDigestStop');
    if (b) b.onclick = stopDigest;
  }
}

function finishDigestUI(text, note) {
  const out = $('#digestOut');
  if (!out) return;
  const content = text || '';
  out.style.display = '';
  out.innerHTML = `<div class="digest-bar">
      <span class="digest-stat">${note || '生成完成'} · ${content.length} 字</span>
      <button id="btnDigestSave" class="primary">保存</button>
      <button id="btnRegen">重新生成</button>
    </div>
    <textarea class="digest-edit" id="digestEdit"></textarea>`;
  const ta = $('#digestEdit');
  ta.value = content;
  ta.oninput = () => { digestText = ta.value; };
  $('#btnDigestSave').onclick = saveDigestFlow;
  $('#btnRegen').onclick = runDigest;
}

function stopDigest() {
  digestStopping = true;
  invoke('digest_cancel').catch(() => {});
}

async function runDigest() {
  const paths = selectedPaths();
  if (!paths.length) return toast('请先勾选文章');
  try {
    const cfg = await invoke('get_llm_config');
    if (!cfg.has_key) return toast('未配置 LLM，请先在「设置」里填写 API Key');
  } catch (e) {}

  const q = recallState.q || ($('#recallQ') ? $('#recallQ').value.trim() : '');
  digestText = '';
  digestRunning = true;
  digestStopping = false;
  digestErrEvent = false;
  const out = $('#digestOut');
  if (out) { out.style.display = ''; out.innerHTML = ''; }
  ensureLiveUI();

  try {
    await invoke('digest_run', { query: q, paths });
  } catch (e) {
    digestRunning = false;
    const msg = String(e);
    if (!digestErrEvent && !digestStopping) toast(msg, 6000);
  }
}

async function saveDigestFlow() {
  const q = recallState.q || '汇总';
  const firstVault = (state.tree && state.tree[0] && state.tree[0].name) || 'wiki';
  const defPath = `${firstVault}/notes/recall-${makeSlug(q)}.md`;
  const defTitle = `${q} · 汇总`;
  const body = $('#digestEdit') ? $('#digestEdit').value : digestText;
  const sources = selectedPaths();

  const r = await openModal(
    '<h3>保存提炼结果</h3>' +
    '<label>目标路径</label><input name="path" value="' + esc(defPath) + '">' +
    '<label>标题</label><input name="title" value="' + esc(defTitle) + '">' +
    '<div class="row"><button data-act="cancel">取消</button>' +
    '<button class="primary" data-act="ok">保存</button></div>');
  if (!r) return;
  const path = (r.path || '').trim();
  const title = (r.title || '').trim();
  if (!path) return toast('路径不能为空');

  const save = (overwrite) => invoke('save_digest_doc', { path, title, body, sources, overwrite });
  try {
    const saved = await save(false);
    await afterDigestSaved(saved);
  } catch (e) {
    const msg = String(e);
    if (msg.includes('已存在')) {
      if (await askConfirm('文件已存在，覆盖吗？')) {
        try {
          const saved = await save(true);
          await afterDigestSaved(saved);
        } catch (e2) {
          toast(String(e2));
        }
      }
    } else {
      toast(msg);
    }
  }
}

async function afterDigestSaved(saved) {
  toast('已保存到 ' + saved);
  await loadTree();
}

function makeSlug(q) {
  const s = String(q).slice(0, 20).trim().replace(/\s+/g, '-').replace(/[\\/:*?"<>|]/g, '');
  return s || 'digest';
}

/* 流式事件：模块级只绑定一次 */
const tauriEvent = window.__TAURI__.event;
tauriEvent.listen('digest-start', (e) => {
  digestErrEvent = false;
  ensureLiveUI();
  const st = $('#digestLiveStat');
  if (st && e.payload) st.textContent = `生成中… 采用 ${e.payload.used} 篇 · ${e.payload.chars} 字`;
});
tauriEvent.listen('digest-chunk', (e) => {
  digestText += (e.payload && e.payload.delta) || '';
  const pre = $('#digestLive');
  if (pre) pre.textContent = digestText;
});
tauriEvent.listen('digest-done', (e) => {
  digestRunning = false;
  const text = (e.payload && e.payload.text) || digestText;
  digestText = text;
  finishDigestUI(text);
});
tauriEvent.listen('digest-error', (e) => {
  digestRunning = false;
  digestErrEvent = true;
  const msg = (e.payload && e.payload.message) || '生成失败';
  if (digestStopping || msg === '已取消') {
    if (digestText) finishDigestUI(digestText, '已停止');
    else { const out = $('#digestOut'); if (out) { out.style.display = 'none'; out.innerHTML = ''; } }
    return;
  }
  toast(msg, 6000);
  if (digestText) finishDigestUI(digestText, '出错');
  else { const out = $('#digestOut'); if (out) { out.style.display = 'none'; out.innerHTML = ''; } }
});

function showHome(isBack) {
  $('#outline').innerHTML = '';
  $('#main').innerHTML = `<div class="empty">
    <h2>选择一个笔记开始阅读</h2>
    <div>左侧是知识库目录树，支持本地目录与夸克网盘两种存储后端。</div></div>`;
  setView(() => showHome(true), isBack);
}

/* ---------------- 同步 ---------------- */
async function sync(action, btn) {
  btn.disabled = true;
  const old = btn.textContent;
  btn.textContent = '处理中…';
  toast('正在' + ({ pull: '从网盘拉取', push: '推送到网盘', refresh: '刷新远端清单', status: '检查同步状态' }[action]) + '…', 60000);
  try {
    const j = await invoke('sync', { action });
    const tail = (j.stdout || '').trim().split('\n').slice(-12).join('\n');
    toast((j.ok ? '完成\n' : '失败\n') + tail, 8000);
    $('#statusSync').textContent = (j.ok ? '上次同步 ' : '同步失败 ') + new Date().toLocaleTimeString();
    if (action === 'pull') await loadTree();
  } catch (e) {
    toast('请求失败：' + String(e));
  } finally {
    btn.disabled = false;
    btn.textContent = old;
  }
}

async function loadTree() {
  try {
    state.tree = await invoke('get_tree');
  } catch (e) {
    state.tree = [];
    toast(String(e));
  }
  renderTree();
  const n = countFiles(state.tree);
  $('#statusTree').textContent = `目录就绪 · ${n} 篇`;
}

function countFiles(nodes) {
  let n = 0;
  for (const x of nodes || []) {
    if (x.type === 'file') n++;
    else if (x.children) n += countFiles(x.children);
  }
  return n;
}

async function loadMeta() {
  try {
    const j = await invoke('get_meta');
    $('#remoteName').textContent = j.root || '知识库';
    $('#remoteName').title = '数据目录 ' + j.cache + ' · ' + (j.backend === 'quark' ? '夸克网盘' : '本地目录');
    const store = (j.backend === 'quark' ? '夸克网盘' : '本地目录') + ' · ' + j.root +
      ' · 远端 ' + j.remoteFiles + ' 文件 · 清单 ' + (j.manifestUpdated || '从未');
    $('#statusStore').textContent = store;
  } catch (e) {
    $('#statusStore').textContent = String(e);
  }
}

/* ---------------- 新建 ---------------- */
function openModal(html) {
  return new Promise((resolve) => {
    const mask = $('#mask');
    const box = $('#modal');
    box.innerHTML = html;
    mask.classList.add('show');
    const close = (val) => {
      mask.classList.remove('show');
      box.innerHTML = '';
      document.removeEventListener('keydown', onKey);
      resolve(val);
    };
    const readForm = () => {
      const out = {};
      box.querySelectorAll('[name]').forEach((el) => { out[el.name] = el.value.trim(); });
      return out;
    };
    const onKey = (e) => { if (e.key === 'Escape') close(null); };
    document.addEventListener('keydown', onKey);
    box.querySelectorAll('[data-act]').forEach((b) => {
      b.onclick = () => (b.dataset.act === 'ok' ? close(readForm()) : close(null));
    });
    box.querySelectorAll('input').forEach((inp) => {
      inp.onkeydown = (e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          const ok = box.querySelector('[data-act="ok"]');
          if (ok) ok.click();
        }
      };
    });
    const first = box.querySelector('input,select');
    if (first) setTimeout(() => first.focus(), 40);
  });
}

function askConfirm(msg) {
  return openModal('<h3>确认操作</h3><div class="msg">' + esc(msg) + '</div>' +
    '<div class="row"><button data-act="cancel">取消</button>' +
    '<button class="primary" data-act="ok">确定</button></div>')
    .then((v) => v !== null);
}

async function newNote() {
  const vaults = state.tree.length ? state.tree.map((v) => v.name) : ['wiki'];
  const r = await openModal(
    '<h3>新建笔记</h3>' +
    '<label>库</label><select name="vault">' +
    vaults.map((v) => '<option>' + esc(v) + '</option>').join('') + '</select>' +
    '<label>子目录（可留空，支持 a/b 多级）</label><input name="dir" value="notes" placeholder="notes">' +
    '<label>文件名（不用加 .md）</label><input name="name" placeholder="新笔记">' +
    '<div class="row"><button data-act="cancel">取消</button>' +
    '<button class="primary" data-act="ok">创建</button></div>');
  if (!r) return;
  const name = (r.name || '').trim();
  if (!name) return toast('文件名不能为空');
  const clean = name.replace(/[\\/:*?"<>|]/g, '-').trim();
  const rel = [r.vault, (r.dir || '').trim(), clean + '.md'].filter(Boolean).join('/');
  try {
    await invoke('create_doc', { path: rel, title: clean, docType: 'note' });
  } catch (e) {
    return toast('创建失败：' + String(e));
  }
  await loadTree();
  openFile(rel);
  toast('已创建：' + rel);
}

/* ---------------- 设置 ---------------- */
async function openSettings() {
  let cfg;
  try {
    cfg = await invoke('get_llm_config');
  } catch (e) {
    cfg = { base_url: 'https://api.deepseek.com/v1', model: 'deepseek-chat', max_tokens: 8000, has_key: false, key_tail: '' };
  }
  const keyPh = cfg.has_key ? `已保存 ${cfg.key_tail}，留空则不修改` : '未配置';
  const html = '<h3>LLM 设置</h3>' +
    '<label>Base URL</label><input name="base_url" value="' + esc(cfg.base_url || 'https://api.deepseek.com/v1') + '">' +
    '<label>API Key</label><input name="api_key" type="password" placeholder="' + esc(keyPh) + '">' +
    '<label>模型</label><input name="model" value="' + esc(cfg.model || 'deepseek-chat') + '">' +
    '<label>Max tokens</label><input name="max_tokens" type="number" value="' + (cfg.max_tokens || 8000) + '">' +
    '<div style="font-size:11px;color:var(--text-mute);margin-top:10px">Key 以明文保存在本机 ~/.quarkwiki/llm.json</div>' +
    '<div class="row"><button id="btnTest" type="button">测试连接</button><span style="flex:1"></span>' +
    '<button data-act="cancel">取消</button><button class="primary" data-act="ok">保存</button></div>';

  const modalPromise = openModal(html);
  const btnTest = document.getElementById('btnTest');
  if (btnTest) {
    btnTest.onclick = async () => {
      const vals = {};
      document.querySelectorAll('#modal [name]').forEach((el) => { vals[el.name] = el.value.trim(); });
      const old = btnTest.textContent;
      btnTest.disabled = true;
      btnTest.textContent = '测试中…';
      try {
        const reply = await invoke('test_llm_config', {
          baseUrl: vals.base_url,
          apiKey: vals.api_key,
          model: vals.model,
        });
        toast('连接成功：' + reply, 6000);
      } catch (e) {
        toast('连接失败：' + String(e), 8000);
      } finally {
        btnTest.disabled = false;
        btnTest.textContent = old;
      }
    };
  }

  const r = await modalPromise;
  if (!r) return;
  try {
    await invoke('save_llm_config', {
      baseUrl: r.base_url,
      apiKey: r.api_key,
      model: r.model,
      maxTokens: Number(r.max_tokens) || 8000,
    });
    toast('已保存');
  } catch (e) {
    toast('保存失败：' + String(e));
  }
}

/* ---------------- 事件 ---------------- */
$('#q').addEventListener('keydown', (e) => { if (e.key === 'Enter') doSearch(); });
$('#q').addEventListener('input', (e) => { if (!e.target.value.trim()) { renderTree(); showHome(); } });
$('#btnStatus').onclick = (e) => sync('status', e.target);
$('#btnPull').onclick = (e) => sync('pull', e.target);
$('#btnPush').onclick = (e) => sync('push', e.target);
$('#btnNew').onclick = newNote;
$('#btnRecall').onclick = () => recallView();
$('#btnSettings').onclick = openSettings;
$('#btnBack').onclick = goBack;
$('#btnLocate').onclick = locateCurrent;
document.addEventListener('keydown', (e) => {
  if (e.altKey && e.key === 'ArrowLeft') goBack();
});
window.addEventListener('beforeunload', (e) => {
  if (state.dirty) { e.preventDefault(); e.returnValue = ''; }
});

loadMeta();
loadTree();
