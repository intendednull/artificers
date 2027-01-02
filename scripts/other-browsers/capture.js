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

// SafariDriver can omit WebGL surfaces from its screenshots. Keep the
// back buffer for a direct read in this test only.
if (/Safari/.test(navigator.userAgent) && !/Chrome|Mobile/.test(navigator.userAgent)) {
  const get=HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext=function(kind, options) {
    return get.call(this,kind,kind==='webgl2'?{...options,preserveDrawingBuffer:true}:options);
  };
  window.readFrame=()=>{
    const c=document.querySelector('#artificers, #triangle');
    const gl=c.getContext('webgl2');
    if (!gl || gl.isContextLost()) return null;
    const old=gl.getParameter(gl.READ_FRAMEBUFFER_BINDING);
    const w=gl.drawingBufferWidth,h=gl.drawingBufferHeight;
    const data=new Uint8Array(w*h*4);
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER,null);
    gl.readPixels(0,0,w,h,gl.RGBA,gl.UNSIGNED_BYTE,data);
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER,old);
    const canvas=document.createElement('canvas');
    canvas.width=w; canvas.height=h;
    const ctx=canvas.getContext('2d'), img=ctx.createImageData(w,h);
    for(let y=0;y<h;y++) img.data.set(data.subarray(y*w*4,(y+1)*w*4),(h-1-y)*w*4);
    for(let i=3;i<img.data.length;i+=4) img.data[i]=255;
    ctx.putImageData(img,0,0);
    return canvas.toDataURL().split(',')[1];
  };
}

// When the page asked for a Web Lock and when the browser answered, or none at all for a comparison.
(() => {
  try {
    if (sessionStorage.getItem('walk.no_locks')) {
      Object.defineProperty(Navigator.prototype, 'locks', {get: () => undefined});
      return;
    }
  } catch {}
  const request = window.LockManager?.prototype.request;
  if (!request) return;
  const times = window.walkLocks = [], now = () => Math.round(performance.now());
  LockManager.prototype.request = function(name, options, f) {
    const asked = now();
    return request.call(this, name, options, lock => { times.push([asked, now(), !!lock]); return f(lock); });
  };
})();
