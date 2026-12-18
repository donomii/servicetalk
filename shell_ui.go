package main

const shellCSS = `
.shell-bar{display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin:10px 0}.shell-bar input,.shell-bar select{font:13px var(--mono)}.shell-prompt{display:flex;align-items:center;gap:8px;background:#17221d;color:#ecf1e9;border-radius:8px;padding:8px 12px;font:13px var(--mono)}.shell-prompt span{color:#9fd3b5;max-width:220px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.shell-prompt input{flex:1;background:transparent;border:0;color:#ecf1e9;outline:none;font:13px var(--mono);padding:2px 0}#shell-transcript{background:#17221d;color:#ecf1e9;border-radius:8px;padding:12px;margin:10px 0;min-height:140px;max-height:260px;overflow:auto;font:13px/1.6 var(--mono);white-space:pre-wrap;overflow-wrap:anywhere}.shell-cmd{color:#e7ba85}.shell-err{color:#f29b9b}#terminal-screen{height:340px;background:#17221d;border-radius:8px;padding:12px;margin:10px 0;overflow:hidden;min-width:0}#terminal-screen .xterm{height:100%}#terminal-screen .xterm-viewport{overflow-y:auto}#terminal-state{font:12px/1.5 var(--mono);color:var(--muted)}#shell-panel>.runtime-toolbar:first-child,#service-panel>.runtime-toolbar:first-child,#session-panel>.runtime-toolbar:first-child{background:#fff;padding:0 0 12px;border-bottom:1px solid var(--line)}@media(max-width:650px){#terminal-screen{height:280px;padding:6px}}
`

const shellHTML = `
<section id="shell-panel" class="runtime-panel" hidden><div class="runtime-toolbar"><strong>Shell</strong><select id="shell-session" aria-label="Shell session" onchange="chooseShellSession(this.value)"></select><button class="btn" onclick="createShellSession()">New shell</button><button class="btn btn-run" onclick="openDefaultTerminal()">New terminal</button><button class="btn" onclick="inspectShellSession()">Inspect</button><button class="btn" onclick="closeShellPanel()">Close</button></div><div id="shell-message" class="runtime-status" role="status"></div>
 <div class="shell-prompt"><span id="shell-cwd" title="Working directory">~</span><strong>$</strong><input id="shell-line" list="shell-commands" placeholder="Type a command (e.g. ls -la, cd /path, pwd) and press Enter" oninput="suggestShellCommands()" onkeydown="shellLineKey(event)" autocomplete="off" spellcheck="false"><button class="btn btn-run" onclick="runShellLine()">Run</button></div><datalist id="shell-commands"></datalist>
 <div id="shell-transcript" aria-label="Shell output"></div>
 <div id="terminal-area" hidden><div class="shell-bar"><select id="terminal-session" aria-label="Terminal session" onchange="openBrowserTerminal(this.value)"></select><button class="btn" onclick="interruptBrowserTerminal()">Ctrl+C</button><button class="btn" onclick="stopBrowserTerminal()">Stop</button><button class="btn" onclick="inspectBrowserTerminal()">Inspect</button><span id="terminal-state" role="status"></span></div><div id="terminal-screen" aria-label="Interactive terminal"></div></div>
</section>
`

const shellJS = `
let shellPanelVersion=0,shellUIID='',shellHistory=[],shellHistoryIdx=-1,shellCompletionTimer=null,shellCompletionVersion=0,terminalUIID='',terminalRenderedID='',terminalCursor=0,terminalView=null,terminalFit=null,terminalPoll=null,terminalGeneration=0,terminalSending=false,terminalInput='',terminalInputTimer=null,terminalResizeTimer=null,terminalSizeKey='',terminalRunning=false;
function shellMessage(text){document.getElementById('shell-message').textContent=text;}
async function openShellPanel(){closeSession();closeServices();shellPanelVersion++;document.getElementById('shell-panel').hidden=false;await refreshShellSessions();if(!shellUIID)await createShellSession();else{}document.getElementById('shell-line').focus();}
function closeShellPanel(){shellPanelVersion++;document.getElementById('shell-panel').hidden=true;clearTimeout(terminalPoll);clearTimeout(terminalInputTimer);clearTimeout(terminalResizeTimer);terminalGeneration++;terminalInput='';terminalRunning=false;terminalView?.dispose();terminalView=null;terminalFit=null;terminalRenderedID='';}
async function refreshShellSessions(){
 const version=shellPanelVersion;if(document.getElementById('shell-panel').hidden)return;else{}
 try{const response=await fetch('/registry').then(response=>response.json());if(version!==shellPanelVersion)return;else{}const select=document.getElementById('shell-session'),terminals=document.getElementById('terminal-session');select.replaceChildren();terminals.replaceChildren();
  for(const entry of response.registry||[]){if(entry.className==='Shell'){const option=toolElement('option','Shell · '+entry.id.slice(0,8));option.value=entry.id;select.append(option);}else if(entry.className==='Terminal'){const option=toolElement('option','Terminal · '+entry.id.slice(0,8));option.value=entry.id;terminals.append(option);}else{}}
  if([...select.options].some(option=>option.value===shellUIID))select.value=shellUIID;else shellUIID=select.value;if(shellUIID)await chooseShellSession(shellUIID);else{}
  if([...terminals.options].some(option=>option.value===terminalUIID))terminals.value=terminalUIID;else{}document.getElementById('terminal-area').hidden=!terminals.options.length;if(version===shellPanelVersion&&terminals.value&&(!terminalView||terminalRenderedID!==terminals.value))await openBrowserTerminal(terminals.value);else{}
 }catch(error){shellMessage(error.message);}
}
async function createShellSession(){try{const result=await performInteraction({kind:'eval',code:'Shell new'});if(result.error)throw Error(result.error);else{}shellUIID=result.result.objid;await refreshShellSessions();shellMessage('');}catch(error){shellMessage(error.message);}}
async function chooseShellSession(id){shellUIID=id;shellCompletionVersion++;try{const value=await inspectorCall(id,'pwd',[]);if(shellUIID===id){const cwd=document.getElementById('shell-cwd');cwd.textContent=value.str||'~';cwd.title=value.str||'';}else{}}catch(error){shellMessage(error.message);}}
function inspectShellSession(){if(shellUIID){closeShellPanel();showInspect(shellUIID);}else{}}
function parseShellLine(line){
 const tokens=[];let cur='',quote='';
 for(let i=0;i<line.length;i++){
  const ch=line[i];
  if(quote){if(ch===quote)quote='';else if(ch==='\\'&&quote==='"'&&i+1<line.length)cur+=line[++i];else cur+=ch;}
  else if(ch==='"'||ch==="'"){quote=ch;}
  else if(ch==='\\'&&i+1<line.length){cur+=line[++i];}
  else if(/\s/.test(ch)){if(cur){tokens.push(cur);cur='';}else{}}
  else{cur+=ch;}
 }
 if(cur)tokens.push(cur);else{}
 return tokens;
}
function appendShellEntry(cmd,out,err){
 const log=document.getElementById('shell-transcript');
 const head=document.createElement('div');head.className='shell-cmd';head.textContent='$ '+cmd;log.append(head);
 if(out){const body=document.createElement('div');body.textContent=out;log.append(body);}else{}
 if(err){const e=document.createElement('div');e.className='shell-err';e.textContent=err;log.append(e);}else{}
 log.scrollTop=log.scrollHeight;
}
function shellLineKey(event){
 if(event.key==='Enter'){event.preventDefault();runShellLine();}
 else if(event.key==='ArrowUp'&&shellHistory.length){event.preventDefault();shellHistoryIdx=Math.min(shellHistory.length-1,shellHistoryIdx+1);event.target.value=shellHistory[shellHistory.length-1-shellHistoryIdx];}
 else if(event.key==='ArrowDown'){event.preventDefault();shellHistoryIdx=Math.max(-1,shellHistoryIdx-1);event.target.value=shellHistoryIdx<0?'':shellHistory[shellHistory.length-1-shellHistoryIdx];}
 else{}
}
async function runShellLine(){
 const input=document.getElementById('shell-line'),raw=input.value.trim();if(!raw)return;else{}
 if(!shellUIID)await createShellSession();else{}if(!shellUIID)return;else{}
 shellHistory.push(raw);shellHistoryIdx=-1;input.value='';shellMessage('');
 const parts=parseShellLine(raw);if(!parts.length)return;else{}
 const prog=parts[0],rest=parts.slice(1);
 if(prog==='cd'){
  try{const res=await performInteraction({kind:'call',objectId:shellUIID,method:'cd:',args:[{kind:'string',str:rest[0]||''}]});if(res.error)throw Error(res.error);else{}await chooseShellSession(shellUIID);appendShellEntry(raw,'','');}catch(error){appendShellEntry(raw,'',error.message);}
  return;
 }else if(prog==='clear'){document.getElementById('shell-transcript').replaceChildren();return;}else{}
 try{
  const arr=await performInteraction({kind:'eval',code:'{'+rest.map(str=>valueExpression({kind:'string',str})).join('. ')+'}'});if(arr.error)throw Error(arr.error);else{}
  const job=await performInteraction({kind:'call',objectId:shellUIID,method:'exec:args:',args:[{kind:'string',str:prog},arr.result]});if(job.error)throw Error(job.error);else{}
  const id=job.result.objid;
  for(let i=0;i<100;i++){
   const [st,ex,out,errOut,fail]=await Promise.all(['status','exitCode','stdout','stderr','error'].map(m=>inspectorCall(id,m,[])));
   if(st.str!=='running'){
    const exitNum=ex.num??0;
    const code=ex.kind==='number'&&exitNum!==0?'exit '+exitNum:'';
    appendShellEntry(raw,out.str||'',[errOut.str,fail.str,code].filter(Boolean).join('\n'));
    return;
   }else{}
   await new Promise(r=>setTimeout(r,80));
  }
  appendShellEntry(raw,'(running in background: '+id.slice(0,8)+')','');
 }catch(error){appendShellEntry(raw,'',error.message);}
}
async function openDefaultTerminal(){
 if(!shellUIID)await createShellSession();else{}if(!shellUIID)return;else{}
 try{
  const value=await inspectorCall(shellUIID,'env:',[{kind:'string',str:'SHELL'}]);
  const arr=await performInteraction({kind:'eval',code:"{'-i'}"});if(arr.error)throw Error(arr.error);else{}
  const result=await performInteraction({kind:'call',objectId:shellUIID,method:'terminal:args:',args:[{kind:'string',str:value.str||'/bin/sh'},arr.result]});if(result.error)throw Error(result.error);else{}
  terminalUIID=result.result.objid;await refreshShellSessions();if(terminalUIID!==result.result.objid||!terminalView)await openBrowserTerminal(result.result.objid);else{}
 }catch(error){shellMessage(error.message);}
}
async function shellCompletion(id,method,prefix){const value=await inspectorCall(id,method,[{kind:'string',str:prefix}]);const inspection=await fetch('/relationships?id='+encodeURIComponent(value.objid)).then(response=>response.json());if(inspection.error)throw Error(inspection.error);else{}return Object.entries(inspection.instanceVars||{}).sort((a,b)=>Number(a[0].slice(1,-1))-Number(a[0].slice(1,-1))).map(([,value])=>value.str);}
function suggestShellCommands(){const version=++shellCompletionVersion;clearTimeout(shellCompletionTimer);shellCompletionTimer=setTimeout(async()=>{if(!shellUIID)return;else{}const line=document.getElementById('shell-line').value;if(line.includes(' '))return;else{}try{const values=await shellCompletion(shellUIID,'completeCommand:',line);if(version!==shellCompletionVersion)return;else{}const list=document.getElementById('shell-commands');list.replaceChildren();for(const value of values.slice(0,60)){const option=toolElement('option',value);option.value=value;list.append(option);}}catch(error){}},180);}
async function openBrowserTerminal(id){
 if(!id||document.getElementById('shell-panel').hidden)return;else{}clearTimeout(terminalPoll);clearTimeout(terminalInputTimer);clearTimeout(terminalResizeTimer);terminalGeneration++;terminalUIID=id;terminalRenderedID=id;terminalCursor=0;terminalInput='';terminalSizeKey='';terminalRunning=true;terminalView?.dispose();document.getElementById('terminal-screen').replaceChildren();document.getElementById('terminal-area').hidden=false;document.getElementById('terminal-session').value=id;
 terminalView=new Terminal({cursorBlink:true,convertEol:false,fontFamily:'ui-monospace, monospace',fontSize:13,scrollback:3000,theme:{background:'#17221d',foreground:'#ecf1e9',cursor:'#e7ba85'},allowProposedApi:false});terminalFit=new FitAddon.FitAddon();terminalView.loadAddon(terminalFit);terminalView.open(document.getElementById('terminal-screen'));terminalView.onData(text=>{terminalInput+=text;clearTimeout(terminalInputTimer);terminalInputTimer=setTimeout(sendTerminalInput,20);});terminalView.onResize(()=>resizeBrowserTerminal());terminalFit.fit();terminalView.focus();await pollBrowserTerminal(terminalGeneration);
}
async function sendTerminalInput(){
 if(terminalSending||!terminalInput||!terminalUIID||!terminalView)return;else{}const id=terminalUIID,text=terminalInput,generation=terminalGeneration;terminalInput='';terminalSending=true;
 try{await inspectorCall(id,'write:',[{kind:'string',str:text}]);}catch(error){if(generation===terminalGeneration)document.getElementById('terminal-state').textContent='Input failed: '+error.message;else{}}finally{terminalSending=false;if(terminalInput)sendTerminalInput();else{}}
}
async function resizeBrowserTerminal(){
 clearTimeout(terminalResizeTimer);const id=terminalUIID,columns=terminalView?.cols,rows=terminalView?.rows,generation=terminalGeneration,key=id+':'+columns+':'+rows;if(!id||!columns||!rows||key===terminalSizeKey)return;else{}
 terminalResizeTimer=setTimeout(async()=>{if(generation!==terminalGeneration||!terminalRunning)return;else{}try{await inspectorCall(id,'resizeColumns:rows:',[{kind:'number',num:columns},{kind:'number',num:rows}]);if(generation===terminalGeneration)terminalSizeKey=key;else{}}catch(error){if(generation===terminalGeneration&&terminalRunning)document.getElementById('terminal-state').textContent='Resize failed: '+error.message;else{}}},100);
}
async function pollBrowserTerminal(generation){
 if(generation!==terminalGeneration||document.getElementById('shell-panel').hidden)return;else{}const id=terminalUIID;
 try{const value=await inspectorCall(id,'readFrom:',[{kind:'number',num:terminalCursor}]);if(generation!==terminalGeneration)return;else{}const read=JSON.parse(value.str);terminalRunning=['running','idle','starting'].includes(read.status);if(read.dropped){terminalView.reset();}else{}if(read.data){const bytes=Uint8Array.from(atob(read.data),character=>character.charCodeAt(0));terminalView.write(bytes);}else{}terminalCursor=read.nextOffset;document.getElementById('terminal-state').textContent=read.status+(read.exitCode===null?'':' · exit '+read.exitCode)+(read.dropped?' · '+read.dropped+' older bytes no longer available':'');if(read.data||read.status==='running'||read.status==='idle'||read.status==='starting')terminalPoll=setTimeout(()=>pollBrowserTerminal(generation),read.data?20:150);else{}
 }catch(error){if(generation===terminalGeneration){document.getElementById('terminal-state').textContent=error.message;terminalPoll=setTimeout(()=>pollBrowserTerminal(generation),1000);}else{}}
}
async function interruptBrowserTerminal(){if(!terminalUIID)return;else{}try{const result=await performInteraction({kind:'call',objectId:terminalUIID,method:'interrupt',args:[]});if(result.error)throw Error(result.error);else{}}catch(error){shellMessage(error.message);}}
async function stopBrowserTerminal(){if(!terminalUIID)return;else{}try{const result=await performInteraction({kind:'call',objectId:terminalUIID,method:'stop',args:[]});if(result.error)throw Error(result.error);else{}}catch(error){shellMessage(error.message);}}
function inspectBrowserTerminal(){if(terminalUIID){const id=terminalUIID;closeShellPanel();showInspect(id);}else{}}
const terminalObserver=new ResizeObserver(()=>{if(terminalView&&!document.getElementById('shell-panel').hidden){terminalFit.fit();resizeBrowserTerminal();}else{}});terminalObserver.observe(document.getElementById('terminal-screen'));
`