import { flags } from "../interaction-audit/report.mjs";
import { writeFileSync } from 'node:fs';
const escape = (value) =>
  String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
const count = (s, p) => s.filter(p).length;

export function publish(root, { summary: s, results }) {
  const rows = results.flatMap((c) => c.shots.filter((t) => t.fields).map((t) => ({ ...t, id: c.id })));
  const median = (list) => {
    if (!list.length) return '—';
    list.sort((a, b) => a - b);
    return ((list[Math.floor(list.length / 2)] + list[Math.floor((list.length - 1) / 2)]) / 2).toFixed(3);
  };
  const stats = (type) => {
    const list = rows.filter((r) => r.id.startsWith(s.probes ? 'probe/hover/' : 'pixel/') === type);
    return [
      s.probes ? (type ? 'ref-hover' : 'ref-contextmenu') : (type ? 'pixel-check' : 'ui-pair + fixtures'),
      list.length,
      count(list, (r) => Object.keys(r.fields).length),
      count(list, (r) => r.preconditions.length),
      median(list.map((r) => r.percent)) + '%',
    ];
  };
  const md = [
    '## VS Code 1.151.1 × RSCode',
    'rokartur/rscode @ ' + s.revision,
    s.cases +
      ' cases · ' +
      s.measured +
      '/' +
      s.planned +
      ' paired frames · ' +
      s.errors +
      ' execution errors · ' +
      s.excluded +
      ' excluded cases · ' +
      s.blocked +
      ' blocked cases · ' +
      s.unavailable +
      ' unavailable frames · ' +
      s.requirements +
      ' cases with environment or input caveats',
    'Scale ' + s.scale + '×, ' + (1024 * s.scale) + ' × ' + (768 * s.scale) + ' pixels.',
    '',
    '| Source | Paired frames | State differences | Reference preconditions missed | Median changed pixels excluding AA |',
    '| --- | ---: | ---: | ---: | ---: |',
    ...[true, false].map((v) => '| ' + stats(v).join(' | ') + ' |'),
    '',
    'Differences include downstream drift. A captured frame is not a passing test. See index.html and report.json for per-frame evidence.',
    ...results.filter((c) => c.errors.length).map((c) => '- ' + c.id + ' — ' + c.errors.length + ' errors'),
  ];
  writeFileSync(root + '/summary.md', md.join('\n') + '\n');
  const html = results
    .map((c) => {
      const notes = [
        c.excluded,
        c.blocked,
        ...c.errors,
        ...c.requirements,
        c.shots.some((t) => t.fields?.panelRect) &&
          '面板尺寸有差异。两端首次启动视口为 ' +
          (c.startupViewport?.join(' × ') ?? '未记录') + '，随后缩放到 1024 × 768。',
        ...(c.missed || []).map((e) => 'VS #' + e.seq + ' ' + e.reason),
        c.windowInputs && '主窗口按键、释放及等待共 ' + c.windowInputs.samples +
          ' 步，cpui 发出 ' + c.windowInputs.requests + ' 次 UI 开窗请求',
        ...(c.unavailable || []).filter((e) => e.reason !== 'secondary-window')
          .map((e) => 'RS #' + e.seq + ' ' + e.reason),
      ].filter(Boolean);
      const heading = '<a href="' + escape(c.id) + '/baseline.json">' + escape(c.id) + '</a>' +
        (c.windowInputs ? ' · <a href="' + escape(c.id) + '/window-inputs.json">开窗请求</a>' : '') +
        (c.dom ? ' · <a href="' + escape(c.id) + '/dom.json">DOM</a>' : '');
      const line = (label, body, category = '') =>
        '<tr class="' + category + '"><td>' + heading + '<br>' + escape(label) + '</td>' + body + '</tr>';
      return (
        (notes.length
          ? line(
              c.planned + ' 帧',
              '<td colspan="3">' + notes.map(escape).join('<br>') + '</td>',
              c.excluded ? 'skip' : c.errors.length ? 'error' : 'note',
            )
          : '') +
        c.shots
          .map((t) => {
            if (!t.fields) {
              const ref = t.referenceOnly
                ? '<a target="_blank" href="' + escape(c.id) + '/vs-' + t.seq + '.png">仅 VS 截图</a> · '
                : '';
              return line(t.name, '<td colspan="3">' + ref + escape(t.unavailable || '缺少证据') + '</td>', 'note');
            }
            const detail = Object.entries(t.fields)
              .map(([key, value]) => '<b>' + escape(key) + '</b> ' + escape(JSON.stringify(value)))
              .join('<br>');
            const links = ['vs', 'rs', 'diff']
              .map(
                (name, i) =>
                  '<a target="_blank" href="' +
                  escape(c.id) +
                  '/' +
                  name +
                  '-' +
                  t.seq +
                  '.png">' +
                  ['VS', 'RS', '差异'][i] +
                  '</a>',
              )
              .join(' · ');
            return line(
              '#' + t.seq + ' ' + t.name,
              '<td>' +
                escape(t.hit) +
                ' @ ' +
                t.point.join(', ') +
                '<br>' +
                escape(t.tip) +
                '</td><td>' +
                (c.requirements.length ? '<b>环境或输入受限</b> ' + c.requirements.map(escape).join(' · ') + '<br>' : '') +
                (t.preconditions.length
                  ? '<b>前置条件未满足</b> ' + escape(t.preconditions.join(', ')) + '<br>'
                  : '') +
                (t.firstChange ? '<b>首次状态差异</b><br>' : '') +
                detail +
                '</td><td>' +
                t.percent +
                '%<br>' +
                links +
                '<br><button type="button">并排查看</button>' +
                '</td>',
              t.preconditions.length || c.requirements.length ? 'note' : t.firstChange ? 'changed first' : detail ? 'changed' : '',
            );
          })
          .join('')
      );
    })
    .join('');
  writeFileSync(
    root + '/index.html',
    '<!doctype html><html lang="zh"><meta charset="utf-8"><title>RSCode · VS Code 1.151.1</title>' +
      '<style>body{font:14px/1.55 system-ui;margin:2em;color:#19273c}table{border-collapse:collapse;width:100%}td,th{padding:9px;border-bottom:1px solid #ddd;vertical-align:top;text-align:left}td{max-width:30vw;overflow-wrap:anywhere}th,header{position:sticky;top:0;background:white}th{top:54px}header{padding:8px 0;z-index:1}input,select{padding:8px}a{color:#1255a5}.skip{background:#eee}.note{background:#fff4cf}.error{background:#ffe6e6}.changed b{color:#902b0a}td:last-child{min-width:118px}</style>' +
      '<h1>VS Code 1.151.1 与 RSCode</h1><p>' +
      s.cases +
      ' 组 · 双端取证 ' +
      s.measured +
      ' / ' +
      s.planned +
      ' 帧 · 字段差异 ' +
      s.stateDifferences +
      ' 帧 · 执行错误 ' +
      s.errors +
      ' 组 · 范围外 ' +
      s.excluded +
      ' 组 · 环境阻塞 ' +
      s.blocked +
      ' 组 · 未取到双端窗口 ' +
      s.unavailable +
      ' 帧</p>' +
      '<p>按上游顺序重放。字段值依次为 VS、RS，菜单列出变化项。黄色行标注环境或前置条件，红色行标注执行错误。逻辑视口 1024 × 768，按 ' + s.scale + '× 实际渲染像素计算，剔除单列的抗锯齿像素。连续步骤可能受前一步差异影响。<a href="report.json">完整数据</a></p>' +
      '<header><input id="query" type="search" size="42" placeholder="按脚本名、命中控件或差异字段筛选"> <select id="kind"><option value="">全部</option><option value="changed">无前置限制的字段差异</option>' + (s.sequences ? '<option value="first">首次状态差异（' + s.sequences + ' 组）</option>' : '') + '<option value="note">待核与阻塞</option><option value="error">执行错误</option><option value="skip">范围外</option></select></header>' +
      '<table><thead><tr><th>脚本与截图点</th><th>VS 命中与提示</th><th>状态差异</th><th>像素与证据</th></tr></thead><tbody>' +
      html +
      String.raw`</tbody></table>
      <style>
        dialog{width:94vw;border:0;border-radius:8px}dialog::backdrop{background:#0009}
        dialog form{float:right}dialog section{display:flex;gap:8px}section a{flex:1;min-width:0}
        section img{display:block;width:100%;height:auto}button{cursor:pointer;padding:4px 9px}
        @media(max-width:950px){dialog section{display:block}}
      </style>
      <dialog aria-labelledby="case"><form method="dialog"><button>关闭</button></form>
      <h2 id="case"></h2><section></section></dialog>
      <script>
      const dialog=document.querySelector("dialog"), cards=dialog.querySelector("section")
      document.querySelector("tbody").onclick=e=>{
        if(!e.target.matches("button"))return
        const row=e.target.closest("tr")
        dialog.querySelector("h2").textContent=row.cells[0].innerText.replace("\n"," · ")
        cards.replaceChildren(...Array.from(e.target.parentNode.querySelectorAll("a"),(link,i)=>{
          const card=link.cloneNode(false),img=new Image()
          img.alt=["VS Code","RSCode","差异"][i]
          img.src=card.href
          card.append(img.alt,img)
          return card
        }))
        dialog.showModal()
      }
      dialog.onclose=()=>cards.replaceChildren()
      const q=document.querySelector("input"),k=document.querySelector("select");function filter(){for(const r of document.querySelectorAll("tbody tr"))r.hidden=!!(k.value&&!r.classList.contains(k.value))||!r.textContent.toLowerCase().includes(q.value.toLowerCase())}q.oninput=k.onchange=filter</script></html>`,
  );
}

// A static page keeps the complete artifact browsable over file:// without a server.
export function coveragePage(behavior, summary, probes, sweep, reproduce) {
  const scopes = {
    probe: '差异探针', partial: '部分对应', direct: '直接对应',
    unmapped: 'UI 缺口', internal: '内部测试', excluded: '明确排除',
  };
  const entries = Object.entries(behavior.cases);
  const active = entries.filter(([,c]) => !['internal','excluded'].includes(c.scope)).length;
  const unexpected = Object.values(behavior.runs).reduce((n, r) => n + Object.keys(r.unexpected || {}).length, 0);
  const known = Object.values(behavior.runs).reduce((n, r) => n + Object.keys(r.known).length, 0);
  const rows = entries.map(([id, c]) => {
    const [file, name] = id.split('::');
    const upstream = 'https://github.com/rokartur/rscode/blob/' + behavior.revision + '/' + behavior.tree + file + '#L' + c.line;
    const evidence = c.evidence.map((t) => {
      const run = behavior.runs[t.target];
      const code = run.known[t.filter];
      const message = Object.hasOwn(run.unexpected || {}, t.filter) ? '新失败 ' + run.unexpected[t.filter] :
        code ? behavior.expected_differences[t.test].panic : '通过';
      return '<details><summary>' + escape(message) + '</summary><p>' + escape(t.note) +
        '</p><a href="' + escape(run.log) + '">' + escape(t.location) + ' · 日志</a>' +
        '<pre>' + escape(reproduce(run, t.filter)) + '</pre></details>';
    }).join('');
    return '<tr data-kind="' + c.scope + '"><td><a href="' + escape(upstream) + '">' + escape(file) + ' · ' +
      c.line + '</a><br><code>' + escape(name) + '</code></td><td>' + scopes[c.scope] + '</td><td>' +
      (c.review ? '<div>' + (c.kind === 'mixed' ? '仅验交互 · ' : '') + escape(c.review) + '</div>' : '') +
      (evidence || escape([c.excluded, c.gap].filter(Boolean).join(' · '))) + '</td></tr>';
  });
  return `<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>RSCode · 工作台验证</title><style>
*{box-sizing:border-box}body{background:#101418;color:#e7edf1;font:15px/1.55 system-ui;margin:0 auto;max-width:1600px;padding:1rem 3vw 5rem}
header{color:#9db4c3;margin:1rem 0}h1{font-size:1.7rem;line-height:1.25;margin:.5rem 0}a{color:#8bcfff;text-decoration:none}a:hover{text-decoration:underline}
nav,section{display:flex;align-items:center;gap:.6rem;flex-wrap:wrap}nav a,input,select{padding:.5rem .75rem;border-radius:5px;border:1px solid #435361;color:#d4ebfe;background:#1e2a34;font:inherit}
section{position:sticky;top:0;background:#101418;padding:1rem 0}input{flex:1;min-width:12rem}output{min-width:8em;color:#bad3e1}
table{width:100%;border-collapse:collapse;table-layout:fixed;text-align:left}th,td{padding:.65rem .5rem;border-bottom:1px solid #303e49;vertical-align:top;overflow-wrap:anywhere}th{color:#9db4c3}
th:first-child{width:32%}th:nth-child(2){width:7em}td:nth-child(2){color:#a2b3be}tr[data-kind="probe"] td:nth-child(2){color:#ffb58b}tr[data-kind="direct"] td:nth-child(2){color:#77d9b6}
summary{cursor:pointer}details[open]{background:#18242d;padding:.6rem}code,pre{font-size:.9em}pre{white-space:pre-wrap;color:#c1e5cf;user-select:all}
@media(max-width:680px){body{font-size:13px}th:nth-child(2){width:4.8em}}
</style><header>VS Code 1.151.1 · RSCode · rokartur/rscode @ ${escape(behavior.revision.slice(0, 8))}</header>
<h1>工作台像素与交互验证</h1>
<nav><a href="regions.html">分区对拍与控件坐标</a><a href="runs/index.html">逐帧对拍 · ${summary.measured}</a><a href="reference/index.html">四主题悬停与右键 · ${probes.measured}</a><a href="debug-hits/index.html">调试控件复测</a><a href="interaction/index.html">位置扫描 · ${sweep.points}</a><a href="coverage.tsv">下载逐项表</a><a href="verification.md">汇总报告</a></nav>
<p>筛查 ${entries.length} 项，UI 与交互范围内共 ${active} 项。本次复现 ${known} 条已登记的失败断言，另有 ${unexpected} 条新失败。一个声明可关联多条断言，部分前置条件缺失会影响后续操作。展开实测值查看覆盖范围、日志和复现命令。</p>
<section><input type="search" aria-label="搜索" placeholder="按模块、命令、实测值或编号搜索，例如 RK-4620"><select aria-label="移植范围"><option value="active">UI 与交互 · ${active}</option><option value="">全部声明</option>${Object.entries(scopes).map(([k, name]) => '<option value="' + k + '">' + name + ' · ' + (behavior.totals[k] || 0) + '</option>').join('')}</select><output aria-live="polite"></output></section>
<table><thead><tr><th>上游源码与断言</th><th>移植范围</th><th>本地实测值或缺口</th></tr></thead><tbody>${rows.join('\n')}</tbody></table>
<script>
const q=document.querySelector("input"),s=document.querySelector("select"),count=document.querySelector("output");
const rows=Array.from(document.querySelectorAll("tbody tr"),r=>[r,r.textContent.toLowerCase()]);
function filter(){
  const words=q.value.trim().toLowerCase().split(/\\s+/);
  let n=0;
  for(const [r,text] of rows){
    const mismatch=s.value==='active'?['internal','excluded'].includes(r.dataset.kind):s.value&&s.value!==r.dataset.kind;
    r.hidden=!!(mismatch || !words.every(w=>text.includes(w)));
    if(!r.hidden) n++;
  }
  count.textContent=n+" / "+rows.length+" 项";
}
q.oninput=s.onchange=filter;filter();
</script></html>`;
}

// Keep the local PNGs at their original resolution when enlarging a hotspot.
export function regionPage(frames, labels, stats, events, sampling=[]) {
  const interesting = new Map();
  for (const r of events) {
    if ((!r.rect && !r.issues.includes('maximized')) ||
        r.issues.some((i)=>['uncertain','excluded'].includes(i))) continue;
    for (const issue of ['region','menu','tip','extraTip','pointer','paint','press','submenu','layout','popup','recorder','maximized','editorVisible','navigation','scopeTab','shortcutTitle','formatOnSave']) {
      if (r.issues.includes(issue) && !interesting.has(r.key+'#'+issue)) interesting.set(r.key+'#'+issue,[issue,r]);
    }
  }
  const items = [...interesting.values()].map(([issue,r])=>{
    const link = (e) => '<a href="interaction/index.html#'+escape(r.scene)+'-'+e.seq+'">('+e.point.join(', ')+')</a>';
    return '<tr><td>'+escape(labels[r.zone] || r.zone || '偏好窗口')+'</td><td>'+escape(r.scene)+' · '+escape(r.target)+'</td><td>'+
      escape(r.peer && issue==='region' ? r.peer.kind+'分区不同' : flags[issue])+'</td><td>'+link(r)+
      (issue==='region' && r.peer ? ' ↔ '+link(r.peer):'')+'</td></tr>';
  });
  const rows = frames.flatMap((f)=>Object.entries(f.areas).map(([id,[area,n,aa,x,y,peak]])=>{
    const kind=f.limited?'受限':f.first?'首次偏离':({probe:'四主题',static:'静态',actions:'脚本'})[f.type];
    const data = [f.path,f.seq,x,y];
    return {value:n/area, row:'<tr data-group="'+kind+'" data-area="'+id+'"><td>'+escape(labels[id])+' · '+kind+
      '</td><td>'+escape(f.path)+' #'+f.seq+' · '+escape(f.name)+'<small>'+escape(f.fields.join(', '))+
      '</small></td><td>'+ (100*n/area).toFixed(2)+'%<small>'+n.toLocaleString('en-US')+' / '+area.toLocaleString('en-US')+
      '</small></td><td>'+aa.toLocaleString('en-US')+'</td><td>'+(peak?'<button data-frame="'+escape(JSON.stringify(data))+'">'+x+', '+y+' · '+peak+' px</button>':'无差异')+'</td></tr>'};
  })).sort((a,b)=>b.value-a.value);
  return `<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>工作台分区 · VS Code 1.151.1</title><style>
*{box-sizing:border-box}body{font:15px/1.55 system-ui;margin:2rem auto;padding:0 3vw 5rem;max-width:1440px;background:#101418;color:#e7edf1}
h1,h2{line-height:1.27}nav,header,section{display:flex;gap:12px;align-items:center;flex-wrap:wrap}
nav a,a{color:#8bcfff;text-decoration:none}a:hover{text-decoration:underline}small{color:#a7bfcb;display:block}
header{background:#101418;position:sticky;top:0;padding:12px 0}input,select,button{color:#d4ebfe;background:#1e2a34;border:1px solid #435361;border-radius:5px;padding:7px 10px;font:inherit}
input{flex:1}button{cursor:pointer}button:hover,select:hover{background:#304559}
table{width:100%;border-collapse:collapse;text-align:left}th,td{border-bottom:1px solid #303e49;padding:7px;overflow-wrap:anywhere}th,p{color:#b1c6d2}tr:hover{background:#18242d}
dialog{width:96vw;border:none;background:#17212b;color:inherit}dialog::backdrop{background:#000a}
section a{flex:1;min-width:0}section img{width:100%;display:block}section div{overflow:hidden;position:relative;aspect-ratio:2;image-rendering:pixelated;margin:10px 0}
section div img{position:absolute;width:400%}section div:after{position:absolute;content:"";width:12.5%;height:25%;left:var(--x);top:var(--y);outline:2px dashed #55f7df;outline-offset:1px}
@media(max-width:800px){section{display:block}body{font-size:13px}button{font-size:12px}}
</style><nav><a href="index.html">工作台验证</a><a href="#frames">像素定位</a><a href="#controls">控件坐标</a><a href="interaction/index.html">完整操作记录</a></nav>
<h1>分区差异 · ${frames.length} 对画面</h1>
<p>按 VS Code 实测矩形分配同一坐标下的像素。前景弹层优先，每个像素只计一次。汇总按面积加权，排除有环境或输入限制的帧。交互帧只标有实测范围的区域。区域错位可能放大差异率。</p>
<table><thead><tr><th>来源</th><th>区域</th><th>帧数</th><th>差异率</th><th>差异像素</th><th>抗锯齿像素</th></tr></thead><tbody>${stats.map(row=>'<tr>'+row.map(n=>'<td>'+n+'</td>').join('')+'</tr>').join('')}</tbody></table>
<h2 id="controls">控件实际采样范围</h2>
<p>只计可比且命中矩形内部的事件，按场景和控件去重。多点要求至少两个不同位置的指针或停留提示。四项齐全表示采到多点、按下、释放和右击，仍需检查动作结果。</p>
<table><thead><tr><th>区域</th><th>控件</th><th>多点</th><th>按下</th><th>释放</th><th>右击</th><th>四项齐全</th><th>内部右击无变化</th></tr></thead><tbody>${sampling.map(row=>'<tr>'+row.map(n=>'<td>'+escape(n)+'</td>').join('')+'</tr>').join('')}</tbody></table>
<h2>同一控件内的不同落点</h2><p>每个控件每种信号列一例，点击坐标可查看当时的双端画面和后续操作。完整事件见位置扫描。</p>
<details><summary>展开 ${items.length} 条分区、菜单、按下和悬停信号</summary><table><thead><tr><th>区域</th><th>场景与控件</th><th>差异</th><th>坐标</th></tr></thead><tbody>${items.join('')}</tbody></table></details>
<h2 id="frames">逐帧像素定位</h2><p>点击坐标放大该区域变化最多的 32 × 32 逻辑像素方块，框线外保留上下文。红色为非抗锯齿差异，黄色为抗锯齿差异。其余画面保留所有未划入实测区域的像素。</p>
<header><input aria-label="搜索画面" placeholder="终端、文件名、脚本或差异字段"><select aria-label="区域"><option value="">全部区域</option>${Object.entries(labels).filter(([k])=>frames.some((f)=>f.areas[k])).map(([k,v])=>'<option value="'+k+'">'+v+'</option>').join('')}</select>
<select aria-label="来源"><option value="">全部来源</option><option>首次偏离</option><option>静态</option><option>脚本</option><option>四主题</option><option>受限</option></select><output></output></header>
<table><thead><tr><th>区域</th><th>脚本与字段</th><th>非抗锯齿差异</th><th>抗锯齿</th><th>放大查看</th></tr></thead><tbody id="pairs">${rows.map(r=>r.row).join('')}</tbody></table>
<dialog><form method="dialog"><button>关闭</button></form><h2></h2><section></section></dialog>
<script>
const rows=Array.from(document.querySelectorAll("#pairs tr"),r=>[r,r.textContent.toLowerCase()]);
const [area,kind]=document.querySelectorAll("select"),q=document.querySelector("input");
function filter(){
 const words=q.value.trim().toLowerCase().split(/\\s+/);let n=0;
 for(const [r,text] of rows){
  r.hidden=!!((area.value && area.value!==r.dataset.area)||(kind.value && kind.value!==r.dataset.group)||!words.every(w=>text.includes(w)))
  if(!r.hidden)n++
 }
 document.querySelector("output").textContent=n+" / "+rows.length+" 个区域"
}
area.onchange=kind.onchange=q.oninput=filter;filter()
const dialog=document.querySelector("dialog"),cards=dialog.querySelector("section")
document.querySelector("#pairs").onclick=e=>{
 if(!e.target.dataset.frame)return
 const [path,seq,x,y]=JSON.parse(e.target.dataset.frame)
 const left=Math.min(768,Math.max(x-112,0)),top=Math.min(640,Math.max(y-48,0))
 dialog.querySelector("h2").textContent=path+" #"+seq+" · ("+x+", "+y+")"
 cards.replaceChildren(...["vs","rs","diff"].map((name,i)=>{
  const a=document.createElement("a"),clip=document.createElement("div"),wide=new Image(),zoom=new Image()
  a.target="_blank";a.href=path+"/"+name+"-"+seq+".png";wide.src=zoom.src=a.href
  wide.alt=["VS Code","RSCode","差异"][i];zoom.alt=wide.alt+" 局部"
  clip.style.setProperty("--x",(x-left)*100/256+"%");clip.style.setProperty("--y",(y-top)*100/128+"%")
  zoom.style.left=-left*100/256+"%";zoom.style.top=-top*100/128+"%"
  clip.append(zoom);a.append(wide.alt,clip,wide);return a
 }))
 dialog.showModal()
}
dialog.onclose=()=>cards.replaceChildren()
</script></html>`;
}
