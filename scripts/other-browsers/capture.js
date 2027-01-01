// Before the first application script. Never collect URLs, storage or socket traffic.
(() => {
  const lines = window.walkLogs = [];
  function record(level, ...args) {
    const line = level+' '+args.map(a=>String(a)).join(' ').slice(0,800)
      .replace(/(?:https?|wss?):\/\/\S+|[a-f0-9]{32,}/gi,'[redacted]');
    if (lines.length < 400 && !lines.includes(line)) lines.push(line);
  }
  for (const level of ['log','debug','info','warn','error']) {
    const original = console[level];
    console[level] = (...args) => { record(level,...args); original.apply(console,args); };
  }
  addEventListener('error',e=>record('error',e.message));
  addEventListener('unhandledrejection',e=>record('error',e.reason));
  for (const type of ['webglcontextlost','webglcontextrestored','webglcontextcreationerror']) {
    addEventListener(type,e=>record(type,e.target.id,performance.now(),e.statusMessage),true);
  }
  const proto = WebGL2RenderingContext.prototype;
  for (const [fn,status,log] of [['compileShader','COMPILE_STATUS','getShaderInfoLog'],['linkProgram','LINK_STATUS','getProgramInfoLog']]) {
    const original = proto[fn];
    proto[fn] = function(object) {
      original.call(this,object);
      const ok = fn==='compileShader' ? this.getShaderParameter(object,this[status]) : this.getProgramParameter(object,this[status]);
      if (!ok) record('error',fn,this[log](object));
    };
  }
  if (new URLSearchParams(location.search).has('simctl')) {
    setInterval(()=>{
      const ui = window.__artificers_ui;
      const state = [innerWidth,innerHeight,window.framesOK,!!ui,!!document.getElementById('artificers-loading'),
        !!document.querySelector('[data-qa="overlay.shell.context_lost"]'),lines];
      navigator.sendBeacon('/telemetry', JSON.stringify(state));
    },2000);
  }
})();
