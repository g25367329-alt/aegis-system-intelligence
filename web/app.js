"use strict";
const $ = id => document.getElementById(id);
const state = { live: [], shown: [], paused: false, replay: null, recording: null, sort: "cpu_percent", view: "overview", connected: false };
const fmt = n => Number(n).toFixed(1);
const memPct = s => s.memory_total_bytes ? 100 * s.memory_used_bytes / s.memory_total_bytes : 0;
const clock = t => new Date(t).toLocaleTimeString([], {hour12:false});
function bytes(n) {
  if (!Number.isFinite(n)) return "—";
  const units = ["B","KiB","MiB","GiB","TiB"];
  let i = 0; while (n >= 1024 && i < units.length-1) { n /= 1024; i++; }
  return (i ? n.toFixed(1) : Math.round(n)) + " " + units[i];
}
function flash(message) { $("notice").textContent=message; $("notice").hidden=false; }
function status(text, cls) { $("status").textContent=text; $("status-dot").className=cls; }
function valid(s) {
  return s && s.schema_version===1 && [s.timestamp_ms,s.cpu_percent,s.memory_total_bytes,s.memory_used_bytes,s.network_rx_bps,s.network_tx_bps].every(x=>Number.isFinite(x)&&x>=0)
    && s.cpu_percent<=100 && s.memory_used_bytes<=s.memory_total_bytes
    && Array.isArray(s.processes) && Array.isArray(s.events) && Array.isArray(s.volumes)
    && s.processes.every(p=>p&&typeof p.name==="string"&&[p.pid,p.cpu_percent,p.memory_bytes,p.read_bytes,p.written_bytes].every(n=>Number.isFinite(n)&&n>=0))
    && s.events.every(e=>e&&typeof e.metric==="string"&&Number.isFinite(e.score)&&Number.isFinite(e.value)&&Number.isFinite(e.baseline))
    && s.volumes.every(v=>v&&typeof v.name==="string"&&Number.isFinite(v.total_bytes)&&Number.isFinite(v.available_bytes));
}
function canvas(id) {
  const el=$(id), r=el.getBoundingClientRect(); if(!r.width||!r.height)return null;
  const ratio=Math.min(window.devicePixelRatio||1,2);
  el.width=Math.round(r.width*ratio);el.height=Math.round(r.height*ratio);
  const c=el.getContext("2d");c.scale(ratio,ratio);return {c,w:r.width,h:r.height};
}
function spark(id, values, max) {
  const o=canvas(id);if(!o||values.length<2)return;const {c,w,h}=o;
  const x=i=>i*w/(values.length-1), y=v=>h-3-(h-6)*Math.max(0,Math.min(1,v/max));
  c.beginPath();values.forEach((v,i)=>i?c.lineTo(x(i),y(v)):c.moveTo(x(i),y(v)));
  c.strokeStyle="#61f3cf"; c.lineWidth=1.6;c.stroke();
  c.lineTo(w,h);c.lineTo(0,h);c.closePath();
  const g=c.createLinearGradient(0,0,0,h);g.addColorStop(0,"#61f3cf44");g.addColorStop(1,"#61f3cf04");c.fillStyle=g;c.fill();
}
function drawTimeline(samples) {
  const o=canvas("timeline");if(!o)return;const {c,w,h}=o;
  const left=49,right=w-9,top=10,bottom=h-27,pw=Math.max(1,right-left),ph=Math.max(1,bottom-top);
  c.font="12px system-ui";c.fillStyle="#a9bfcc";c.strokeStyle="#233946";c.lineWidth=1;c.textAlign="right";
  for(let i=0;i<=5;i++){const y=top+ph*i/5;c.beginPath();c.moveTo(left,y);c.lineTo(right,y);c.stroke();c.fillText(String(100-i*20)+"%",left-8,y+4);}
  const ticks=Math.max(2,Math.min(6,Math.floor(pw/90)));c.textAlign="center";for(let i=0;i<=ticks;i++){const x=left+pw*i/ticks;c.beginPath();c.moveTo(x,top);c.lineTo(x,bottom);c.stroke();if(samples.length>1&&i>0&&i<ticks)c.fillText(clock(samples[Math.round((samples.length-1)*i/ticks)].timestamp_ms),x,bottom+19);}
  if(!samples.length){c.fillText("Waiting for live samples",left+pw/2,top+ph/2);return;}
  const x=i=>samples.length===1?right:left+i*pw/(samples.length-1),y=v=>bottom-ph*Math.min(100,Math.max(0,v))/100;
  for(const [get,col,fill] of [[s=>s.cpu_percent,"#61f3cf",true],[memPct,"#b8e4f2",false]]){
    c.beginPath();samples.forEach((s,i)=>i?c.lineTo(x(i),y(get(s))):c.moveTo(x(i),y(get(s))));
    c.lineWidth=2;c.strokeStyle=col;c.stroke();
    if(samples.length===1){c.beginPath();c.arc(x(0),y(get(samples[0])),3,0,Math.PI*2);c.fillStyle=col;c.fill();}
    else if(fill){c.lineTo(right,bottom);c.lineTo(left,bottom);c.closePath();const g=c.createLinearGradient(0,top,0,bottom);g.addColorStop(0,"#61f3cf3b");g.addColorStop(1,"#61f3cf03");c.fillStyle=g;c.fill();}
  }
}
function cell(tr,value){let td=document.createElement("td");td.textContent=value;tr.append(td);}
function rows(s, id, query, max, extended) {
  const body=$(id);body.replaceChildren();if(!s)return;
  const q=query.toLowerCase().trim();
  const data=s.processes.filter(p=>p.name.toLowerCase().includes(q)||String(p.pid).includes(q))
    .sort((a,b)=>b[state.sort]-a[state.sort]||a.pid-b.pid).slice(0,max);
  if(!data.length){const tr=document.createElement("tr"),td=document.createElement("td");td.colSpan=extended?6:4;td.className="empty";td.textContent="No matching processes";tr.append(td);body.append(tr);return;}
  for(const p of data){const tr=document.createElement("tr");cell(tr,p.name||"(unnamed)");cell(tr,p.pid);cell(tr,fmt(p.cpu_percent)+" %");cell(tr,bytes(p.memory_bytes));if(extended){cell(tr,bytes(p.read_bytes));cell(tr,bytes(p.written_bytes));}body.append(tr);}
}
function render() {
  const history=state.replay||state.shown;
  renderHardware(history);
  const s=history.at(-1), subset=history.slice(-Number($("window").value));
  if(s) {
    $("cpu").textContent=fmt(s.cpu_percent)+" %";$("memory").textContent=bytes(s.memory_used_bytes);
    $("memory-detail").textContent=fmt(memPct(s))+" % of "+bytes(s.memory_total_bytes);
    $("network").textContent=bytes(s.network_rx_bps+s.network_tx_bps)+"/s";
    $("network-detail").textContent="↓ "+bytes(s.network_rx_bps)+"/s  ↑ "+bytes(s.network_tx_bps)+"/s";
    $("process-count").textContent=s.process_count+" visible processes · "+s.processes.length+" candidates";
    $("timeline-subtitle").textContent="CPU and memory usage over time ("+subset.length+" samples)";
    $("footer").textContent="Latest interval: "+fmt(s.interval_ms/1000)+"s  |  Data stays local (no external transmission)";
  }
  spark("spark-cpu",subset.map(s=>s.cpu_percent),100);spark("spark-memory",subset.map(memPct),100);
  const n=subset.map(s=>s.network_rx_bps+s.network_tx_bps);spark("spark-network",n,Math.max(1,...n));
  drawTimeline(subset);rows(s,"process-rows",$("search").value,8,false);rows(s,"all-process-rows",$("search-all").value,100,true);
  const ev=$("events");ev.replaceChildren();
  const events=history.flatMap(s=>s.events.map(e=>({e,t:s.timestamp_ms}))).reverse().slice(0,5);
  if(!events.length){const p=document.createElement("p");p.className="empty";p.textContent=s?(history.length<6?"Building anomaly baseline…":"No anomalies in the displayed history."):"Waiting for telemetry.";ev.append(p);}
  for(const {e,t} of events){
    const row=document.createElement("div");row.className="event";
    const time=document.createElement("time");time.textContent=clock(t);const d=document.createElement("div"),title=document.createElement("b"),p=document.createElement("p");
    title.textContent=({cpu_percent:"CPU load spike",memory_percent:"Memory usage spike",network_bytes_per_second:"Network throughput spike"})[e.metric]||e.metric;
    p.textContent=(e.metric==="network_bytes_per_second"?bytes(e.value)+"/s":fmt(e.value)+"%")+" · z-score "+fmt(e.score);d.append(title,p);row.append(time,d);ev.append(row);
  }
  const vol=$("volume-list");vol.replaceChildren();
  for(const v of (s?.volumes||[])){const row=document.createElement("div");row.className="volume";const b=document.createElement("strong"),p=document.createElement("p"),bar=document.createElement("progress");b.textContent=v.name||"Volume";const used=Math.max(0,v.total_bytes-v.available_bytes);p.textContent=bytes(used)+" used · "+bytes(v.available_bytes)+" available";bar.max=Math.max(1,v.total_bytes);bar.value=Math.min(used,bar.max);bar.setAttribute("aria-label","Storage used");row.append(b,p,bar);vol.append(row);}
}
function showView(view){
  state.view=view;for(const id of ["overview","processes","sessions"])$(id).hidden=id!==view;
  document.querySelectorAll("nav button").forEach(b=>{const selected=b.dataset.view===view;b.classList.toggle("selected",selected);if(selected)b.setAttribute("aria-current","page");else b.removeAttribute("aria-current");});
  $("page-title").textContent=view==="overview"?(state.replay?"Session replay":"Live telemetry"):view==="processes"?"Process explorer":"Diagnostic sessions";render();
}
function download(samples, name){
  if(!samples.length){flash("No samples to export yet.");return;}
  const url=URL.createObjectURL(new Blob([samples.map(s=>JSON.stringify(s)).join("\n")+"\n"],{type:"application/x-ndjson"}));
  const a=document.createElement("a");a.href=url;a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(url),2000);
}
function stopRecording(){
  const rec=state.recording;state.recording=null;$("record").textContent="● Record";
  if(rec){download(rec,"aegis-"+Date.now()+".jsonl");flash("Recording finished: "+rec.length+" samples.");}
}
async function poll(){
  try{
    const lastSeen=state.live.at(-1)?.timestamp_ms;
    const response=await fetch(lastSeen?"/api/samples?after="+lastSeen:"/api/samples",{cache:"no-store"});
    if(!response.ok)throw new Error("HTTP "+response.status);
    const raw=await response.json();if(!Array.isArray(raw))throw new Error("Invalid sample response");
    const newest=raw.filter(valid);
    const fresh=[...state.live,...newest].slice(-300);state.live=fresh;state.connected=true;
    if(state.recording){const last=state.recording.at(-1)?.timestamp_ms||0;state.recording.push(...fresh.filter(s=>s.timestamp_ms>last));if(state.recording.length>=3600){state.recording=state.recording.slice(0,3600);stopRecording();}}
    if(!state.paused&&!state.replay){state.shown=fresh;render();}
    if(!state.replay)status(state.paused?"Paused":fresh.length?"Local collector":"Waiting for first sample",fresh.length?"live":"");
  }catch(e){state.connected=false;state.live=[];if(!state.replay)status("Collector unavailable","error");}
  finally{setTimeout(poll,1000);}
}
document.querySelectorAll("nav button").forEach(b=>b.addEventListener("click",()=>showView(b.dataset.view)));
document.querySelectorAll("[data-sort]").forEach(b=>b.addEventListener("click",()=>{state.sort=b.dataset.sort;document.querySelectorAll("[data-sort]").forEach(el=>{el.textContent=(el.dataset.sort==="cpu_percent"?"CPU":"Memory")+(el.dataset.sort===state.sort?" ▾":"");});render();}));
for(const id of ["search","search-all","window"])$(id).addEventListener(id==="window"?"change":"input",render);
$("pause").addEventListener("click",()=>{state.paused=!state.paused;$("pause").textContent=state.paused?"▶ Resume":"Ⅱ Pause";if(!state.paused){state.shown=state.live;render();}status(state.paused?"Paused":state.connected?"Local collector":"Collector unavailable",state.connected?"live":"error");});
$("record").addEventListener("click",()=>{if(state.recording){stopRecording();return;}state.recording=state.live.length?[state.live.at(-1)]:[];$("record").textContent="■ Stop & export";flash("Recording live samples locally. Stop to download (up to 3600 samples).");});
$("export-history").addEventListener("click",()=>download(state.replay||state.live,"aegis-history-"+Date.now()+".jsonl"));
$("import").addEventListener("change",async e=>{
  const file=e.target.files[0];if(!file)return;
  try{if(file.size>32*1024*1024)throw new Error("Recording exceeds 32 MiB browser limit");
    const lines=(await file.text()).split(/\r?\n/).filter(x=>x.trim());const samples=lines.map((l,i)=>{const s=JSON.parse(l);if(!valid(s))throw new Error("Invalid sample at line "+(i+1));return s;});
    if(!samples.length)throw new Error("Empty recording");
    openReplay(samples);
  }catch(err){flash("Unable to open recording: "+err.message);}
});
$("back-live").addEventListener("click",()=>{state.replay=null;state.paused=false;state.shown=state.live;$("pause").textContent="Ⅱ Pause";$("record").disabled=false;$("pause").disabled=false;$("back-live").hidden=true;$("session-summary").textContent="";status(state.connected?(state.live.length?"Local collector":"Waiting for first sample"):"Collector unavailable",state.connected?(state.live.length?"live":""):"error");showView("overview");});

function openReplay(samples) {
    if(state.recording)stopRecording();state.replay=samples.sort((a,b)=>a.timestamp_ms-b.timestamp_ms);$("record").disabled=true;$("pause").disabled=true;$("back-live").hidden=false;
    const peak=samples.reduce((m,s)=>Math.max(m,s.cpu_percent),0);$("session-summary").textContent=samples.length+" samples · peak CPU "+fmt(peak)+"% · "+new Date(samples[0].timestamp_ms).toLocaleString();
    status("Local session replay","");flash("Recording loaded. Overview shows the final sample and selected history window.");showView("overview");
}
function renderHardware(history) {
  try {
    const root=$("gpu-devices");root.replaceChildren();
    const g=history.at(-1)?.gpu;
    if(!g){$("gpu-status").textContent=state.replay?"Recording has no GPU reading":"Waiting for GPU telemetry";return;}
    const stale=!state.replay&&!state.paused&&Date.now()-g.timestamp_ms>15000;
    $("gpu-status").textContent=(state.replay?"Recorded · ":state.paused?"Paused · ":"")+(stale?"Telemetry stale":({ok:"NVIDIA telemetry",initializing:"Detecting hardware…",unavailable:"NVIDIA driver utility not found",no_devices:"No NVIDIA GPU detected",timeout:"GPU query timed out",error:"GPU query failed"}[g.status]||"Unknown status"));
    if(stale||g.status!=="ok")return;
    const value=(n,unit)=>Number.isFinite(n)?n+unit:"—";
    for(const d of g.devices){
      const row=document.createElement("div");row.className="volume gpu-row";
      const title=document.createElement("strong"), stats=document.createElement("p");
      title.textContent="GPU "+d.index+" · "+d.name;
      stats.textContent="Load "+value(d.utilization_percent,"%")+" · VRAM "+value(d.memory_used_mib," MiB")+" / "+value(d.memory_total_mib," MiB")+" · "+value(d.temperature_c," °C");
      row.append(title,stats);
      if(Number.isFinite(d.memory_used_mib)&&d.memory_total_mib>0){const bar=document.createElement("progress");bar.max=d.memory_total_mib;bar.value=d.memory_used_mib;bar.setAttribute("aria-label","GPU memory used");row.append(bar);}
      root.append(row);
      const points=new Map();
      for(const sample of history.slice(-300)){
        const poll=sample.gpu;
        if(poll?.status!=="ok")continue;
        const device=poll.devices.find(x=>x.index===d.index&&x.name===d.name);
        if(Number.isFinite(device?.utilization_percent))points.set(poll.timestamp_ms,device.utilization_percent);
      }
      if(points.size>1){
        const chart=document.createElement("canvas");chart.id="gpu-chart-"+root.childElementCount;
        chart.setAttribute("aria-label","GPU load, 0 to 100 percent");chart.className="gpu-chart";
        row.append(chart);spark(chart.id,[...points.values()],100);
        const label=document.createElement("p");label.textContent="GPU load · "+points.size+" distinct readings · 0–100%";row.append(label);
      }
    }
  } catch(e) {$("gpu-status").textContent="GPU telemetry unavailable";$("gpu-devices").replaceChildren();}
}
async function refreshArchive(){
  try{
    const r=await fetch("/api/storage",{cache:"no-store"});if(!r.ok)throw new Error("HTTP error");
    const a=await r.json();$("archive-status").textContent=a.status==="ok"?a.samples+" samples stored · "+a.retain_hours+"h retention":a.status==="disabled"?"Disabled. Start AEGIS with --database aegis.db to enable.":"Archive unavailable or write failed.";
    $("archive-load").disabled=a.status!=="ok"||!a.samples;
  }catch(e){$("archive-status").textContent="Archive status unavailable";$("archive-load").disabled=true;}
}
$("archive-load").addEventListener("click",async()=>{
  try{const r=await fetch("/api/archive",{cache:"no-store"});if(!r.ok)throw new Error("HTTP "+r.status);
    const samples=await r.json();if(!Array.isArray(samples)||!samples.length||!samples.every(valid))throw new Error("No valid archive samples");
    openReplay(samples);
  }catch(e){flash("Unable to replay archive: "+e.message);}
});
async function refreshDiagnostics(){
  const root=$("diagnostics-findings");
  try{
    const r=await fetch("/api/diagnostics",{cache:"no-store"});
    if(!r.ok)throw new Error("HTTP error");
    const d=await r.json();root.replaceChildren();
    $("diagnostics-status").textContent=({warming_up:"Collecting baseline…",no_rule_triggered:"No configured pressure rule triggered",indicators_detected:"Pressure indicators detected"}[d.status]||"Unknown status")+" · "+d.sample_count+" live samples";
    for(const f of d.findings){
      const row=document.createElement("div");row.className="diagnostic-finding";
      const title=document.createElement("strong"),evidence=document.createElement("p"),advice=document.createElement("p");
      title.textContent=f.metric.toUpperCase()+" · "+f.severity; evidence.textContent=f.evidence; advice.textContent=f.suggestion;
      row.append(title,evidence,advice);root.append(row);
    }
    const note=document.createElement("p");note.className="empty";note.textContent="Live-only indicators; not proven root causes.";root.append(note);
  }catch(e){root.replaceChildren();$("diagnostics-status").textContent="Diagnostics unavailable";}
}
async function pollExtras(){await Promise.all([refreshArchive(),refreshDiagnostics()]);setTimeout(pollExtras,5000);}
window.addEventListener("resize",render);render();poll();pollExtras();

async function readStats(file){
  if(!file)throw new Error("Choose both recordings.");
  if(file.size>32*1024*1024)throw new Error("Each file must be at most 32 MiB.");
  const stats={count:0,cpu:0,memory:0,gpu:null,vram:null,temp:null};
  for(const line of (await file.text()).split(/\r?\n/)){
    if(!line.trim())continue;
    const s=JSON.parse(line);
    if(!valid(s))throw new Error("Invalid sample in "+file.name);
    stats.count++;
    stats.cpu+=(s.cpu_percent-stats.cpu)/stats.count;
    stats.memory=Math.max(stats.memory,memPct(s));
    if(s.gpu?.status==="ok")for(const d of s.gpu.devices){
      for(const [key,n] of [["gpu",d.utilization_percent],["vram",d.memory_used_mib],["temp",d.temperature_c]]){
        if(Number.isFinite(n))stats[key]=stats[key]===null?n:Math.max(stats[key],n);
      }
    }
  }
  if(!stats.count)throw new Error("Empty recording.");
  return stats;
}
$("compare").onclick=async()=>{
  const output=$("comparison");output.replaceChildren();
  try{
    const [a,b]=await Promise.all(["baseline","candidate"].map(id=>readStats($(id).files[0])));
    const table=document.createElement("table");
    const header=table.createTHead().insertRow();
    for(const text of ["Metric","Baseline","Candidate","Change"]){
      const th=document.createElement("th");th.textContent=text;header.append(th);
    }
    const body=table.createTBody();
    for(const [key,name,unit] of [["count","Samples",""],["cpu","Mean CPU","%"],["memory","Peak RAM","%"],["gpu","Peak GPU","%"],["vram","Peak VRAM"," MiB"],["temp","Peak temperature"," °C"]]){
      const row=body.insertRow(), format=n=>key==="count"?String(n):fmt(n);
      cell(row,name);
      for(const n of [a[key],b[key]])cell(row,n===null?"—":format(n)+unit);
      const diff=b[key]-a[key];
      cell(row,a[key]===null||b[key]===null?"—":(diff>0?"+":"")+format(diff)+(unit==="%"?" pp":unit));
    }
    output.append(table);
  }catch(error){output.textContent=error.message;}
};
