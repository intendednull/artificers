{
  description = "Artificers: deterministic falling-sand turn-based PvP";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system:
        f (import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; }));
    in {
      devShells = forAll (pkgs:
        let
          rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          # Must equal the `wasm-bindgen = "=…"` pin in crates/client/Cargo.toml;
          # scripts/check-wasm-bindgen.sh fails on a mismatch.
          wasmBindgenCli = pkgs.wasm-bindgen-cli_0_2_126;
          # cc-rs needs the target headers for the static relay's AWS-LC
          # dependency. The host compiler would emit glibc-specific references.
          relayCC = "${pkgs.pkgsCross.musl64.stdenv.cc}/bin/x86_64-unknown-linux-musl-gcc";
          common = [ rust ] ++ (with pkgs; [ pkg-config clang mold cargo-nextest wasmtime jq ]);
          bevyLibs = with pkgs; [ alsa-lib udev vulkan-loader wayland libxkbcommon
                                  libx11 libxcursor libxi libxrandr ];
        in {
          # Full shell: native windowed client, web build, deploy, browser UI walker (tech §10).
          default = pkgs.mkShell {
            CC_x86_64_unknown_linux_musl = relayCC;
            packages = common ++ [ wasmBindgenCli ] ++ (with pkgs; [
              trunk binaryen brotli flyctl nodejs playwright-driver.browsers
            ]);
            buildInputs = bevyLibs;
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath bevyLibs;
            # The npm `playwright` version must match nixpkgs' playwright-driver.
            PLAYWRIGHT_BROWSERS_PATH = "${pkgs.playwright-driver.browsers}";
            PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS = "true";
            # Speaker safety (AGENTS rule 4, native-spec §3.1): dev shells are silent by default.
            ARTIFICERS_NO_AUDIO = "1";
          };
          # Lean shell: sim, content, proto, agent, ui, harness, relay, CI. No graphics or audio.
          headless = pkgs.mkShell {
            CC_x86_64_unknown_linux_musl = relayCC;
            packages = common;
            ARTIFICERS_NO_AUDIO = "1";
          };
          # Browser-only shell: QA seats and walks against a deployed or prebuilt site
          # (`scripts/qa-seat.mjs`, `ui-walk.mjs` with an existing dist/). No Rust toolchain, so it
          # boots fast on small hosts. Test browsers are always launched with --mute-audio.
          browser = pkgs.mkShell {
            packages = with pkgs; [ nodejs playwright-driver.browsers jq ];
            PLAYWRIGHT_BROWSERS_PATH = "${pkgs.playwright-driver.browsers}";
            PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS = "true";
            ARTIFICERS_NO_AUDIO = "1";
          };
        });
    };
}
