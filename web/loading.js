// Trunk calls these while it fetches the game (`data-initializer` in index.html). `total` is the size
// of the unpacked file, written into the page by the build, and `current` counts unpacked bytes.
export default function () {
  const screen = window.__artificers_loading;
  // The game starts as soon as it is compiled and then blocks the page for seconds, so "Starting up"
  // has to be painted before that: one or two frames, and none if the compiler took longer.
  let painted = Promise.resolve();
  const compile = WebAssembly.instantiateStreaming;
  if (compile) {
    WebAssembly.instantiateStreaming = async (...args) => {
      WebAssembly.instantiateStreaming = compile;
      const game = await compile.apply(WebAssembly, args);
      await painted;
      return game;
    };
  }
  return {
    onProgress: ({ current, total }) => {
      if (current < total) return screen.progress(current / total);
      screen.downloaded();
      painted = new Promise((done) => {
        requestAnimationFrame(() => requestAnimationFrame(done));
        setTimeout(done, 100); // a hidden tab draws no frames
      });
    },
    onFailure: (reason) => {
      console.error(reason);
      screen.failed();
    },
  };
}
