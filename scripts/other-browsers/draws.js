// Simulator-only diagnosis. Preserve setup, uploads and clears. Vary only draw submission.
(() => {
  const mode=new URLSearchParams(location.search).get('draw');
  if (!mode) return;
  const proto=WebGL2RenderingContext.prototype;
  let screen=true, draws=0, sent=0, first=true;
  const bind=proto.bindFramebuffer;
  proto.bindFramebuffer=function(t,f) {
    if (t!==this.READ_FRAMEBUFFER) screen=!f;
    return bind.call(this,t,f);
  };
  for (const name of ['drawElements','drawElementsInstanced','drawArrays','drawArraysInstanced','blitFramebuffer']) {
    const original=proto[name];
    proto[name]=function(...args) {
      draws++;
      if (first) {
        navigator.sendBeacon('/telemetry', JSON.stringify({mode,firstDraw:performance.now()}));
        first=false;
      }
      if (mode==='none' || (mode==='screen' && !screen) || (mode==='targets' && screen)) return;
      sent++;
      return original.apply(this,args);
    };
  }
  setInterval(()=>navigator.sendBeacon('/telemetry', JSON.stringify({mode,draws,sent,at:performance.now(),
    ready:!!window.__artificers_ui && !document.getElementById('artificers-loading'),
    lost:!!document.querySelector('[data-qa="overlay.shell.context_lost"]')})),1000);
})();
