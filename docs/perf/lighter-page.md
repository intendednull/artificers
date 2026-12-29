# Lighter page measurements

No runtime changes selected. The page at 168b1b39 used the same code as 1a7ff829. [Its release check](https://github.com/intendednull/artificers/actions/runs/52436525227) measured 26,247,692 bytes raw, 5,658,283 with the release Brotli command. The combined SIM 47 candidate was 5,665,226. The limit stays 5,750,000. The fifth browser update reached main at 035533e5 after these experiments started.

[Build comparisons](https://github.com/intendednull/artificers/actions/runs/52450672696) used the pinned Rust toolchain (1.97.1) and Node’s default Brotli window. Compare these numbers within this experiment only. The release check uses a different window.

| Recipe | Raw bytes | Node Brotli bytes |
|---|---:|---:|
| Current s, fat LTO and wasm-opt Oz with convergence | 26,247,692 | 5,764,847 |
| Cargo web z with the existing simulator override | 21,508,197 | 4,998,784 |
| Extra Binaryen merging, folding and function reordering | 26,114,457 | 5,941,261 |

Code occupied 23,068,116 bytes and data 2,902,233. Separately compressed, they took 4,854,263 and 762,935 bytes. Of 64,808 functions, exact duplicates accounted for just 24,647 raw bytes. The page also contained 313,987 bytes of JS (64,101 compressed), two fonts (197,608 / 58,707), a 1,535,756-byte WebP and a 1,958,245-byte fallback PNG. Audio files totalled 44,146,571 bytes in the distribution. These are file sizes, not a claim that every file loads at startup.

The extra Binaryen passes increased transfer by 176,414 bytes. [Precompiling the catalogue into JSON](https://github.com/intendednull/artificers/actions/runs/52451024494) saved 87,394 bytes by the release command, too little on its own to justify another build step. The z experiment saved 766,063 bytes in the Node comparison, but had more functions (75,841). Single runs on separate runners cannot establish frame costs. Compare repeated runs with identical settings before adopting any profile.
