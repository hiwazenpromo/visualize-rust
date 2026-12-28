//! Supply-chain allowlist gate (round 121, cargo-trust residual).
//!
//! `cargo --locked --offline` pins resolution, but a tampered or
//! casually regenerated Cargo.lock would silently change which
//! dependency build scripts and proc-macros execute at build time
//! (Cargo runs both unsandboxed; there is no shipped build-script
//! sandbox in Cargo as of this round's research). This module pins
//! the reviewed external package set — name, version AND registry
//! checksum — in source. Lesson builds fail closed if Cargo.lock
//! contains any external package outside this reviewed set, so a
//! new/changed dependency is a deliberate, reviewed edit here,
//! never a silent lockfile drift. Workspace crates (no source)
//! are ours and excluded.

/// Reviewed external packages: (name, version, checksum).
pub const REVIEWED_EXTERNAL: &[(&str, &str, &str)] = &[
    (
        "adler2",
        "2.0.1",
        "320119579fcad9c21884f5c4861d16174d0e06250625266f50fe6898340abefa",
    ),
    (
        "allocator-api2",
        "0.2.22",
        "57b212daf2e827b1ccdd778b7eb48ba433e58cb0e4f27b43cd6b7a608425a014",
    ),
    (
        "android_system_properties",
        "0.1.7",
        "204ddd8b860c1ff4b89d3cef1d23180caa4d0c34d34c9c2b009bc441ffb94d0f",
    ),
    (
        "arrayvec",
        "0.7.9",
        "47a64a0fd06e123e9e3cf3ad01432af17dcab8185e8023edcf184fe696f9675d",
    ),
    (
        "ash",
        "0.38.0+1.3.281",
        "0bb44936d800fea8f016d7f2311c6a4f97aebd5dc86f09906139ec848cf3a46f",
    ),
    (
        "autocfg",
        "1.5.2",
        "107d767ae7f210ff0fc54d5c3a5b82d419af40bac5d038cc0a8a85c1c9720d0c",
    ),
    (
        "bit-set",
        "0.11.1",
        "56d87354e4229f54a44f7bf2435906a4656dba36026ab6eaca629a2c436a691c",
    ),
    (
        "bit-vec",
        "0.10.2",
        "72503af1e72be411d74ca45cd6b309878fcb35354e252fc2a3a8bda3a97082a0",
    ),
    (
        "bitflags",
        "2.13.2",
        "3ded4057c258ba199e2d26386d3af3780957ecaee6c4ef4041c6b4b8b97c0b06",
    ),
    (
        "block2",
        "0.6.2",
        "cdeb9d870516001442e364c5220d3574d2da8dc765554b4a617230d33fa58ef5",
    ),
    (
        "bumpalo",
        "3.20.4",
        "87a0cf66fd1eb2fb7b822cb78370d82303750809bc6ba855f3f58e517d3238db",
    ),
    (
        "bytemuck",
        "1.25.2",
        "95832e849adfb21180ccb6826a99da14e5d266ae5c2e668e1602cf234f153797",
    ),
    (
        "bytemuck_derive",
        "1.12.1",
        "6a1f896587b6f2c069c73d2f0913e2d590c3990285cd2f0b6aa02b786b4c679c",
    ),
    (
        "cfg-if",
        "1.0.5",
        "4e7648175b45a9a48536d676f68d918270699102aa8dab5496df06904c914600",
    ),
    (
        "cfg_aliases",
        "0.2.2",
        "f079e83a288787bcd14a6aea84cee5c87a67c5a3e660c30f557a3d24761b3527",
    ),
    (
        "codespan-reporting",
        "0.13.1",
        "af491d569909a7e4dee0ad7db7f5341fef5c614d5b8ec8cf765732aba3cff681",
    ),
    (
        "concurrent-queue",
        "2.5.0",
        "4ca0197aee26d1ae37445ee532fefce43251d24cc7c166799f4d46817f1d3973",
    ),
    (
        "core_maths",
        "0.1.1",
        "77745e017f5edba1a9c1d854f6f3a52dac8a12dd5af5d2f54aecf61e43d80d30",
    ),
    (
        "crossbeam-utils",
        "0.8.23",
        "a31eee39dddec8330830986fcd7625edb5a24ec90ea038215273bbc3adb08ac6",
    ),
    (
        "crunchy",
        "0.2.4",
        "460fbee9c2c2f33933d720630a6a0bac33ba7053db5344fac858d4b8952d77d5",
    ),
    (
        "dispatch2",
        "0.3.1",
        "1e0e367e4e7da84520dedcac1901e4da967309406d1e51017ae1abfb97adbd38",
    ),
    (
        "dlib",
        "0.5.3",
        "ab8ecd87370524b461f8557c119c405552c396ed91fc0a8eec68679eab26f94a",
    ),
    (
        "document-features",
        "0.2.12",
        "d4b8a88685455ed29a21542a33abd9cb6510b6b129abadabdcef0f4c55bc8f61",
    ),
    (
        "equivalent",
        "1.0.3",
        "00d174d5400e5e8fd687ad1049e2f578285fa914201b1af7e8b112a4546bd826",
    ),
    (
        "foldhash",
        "0.2.0",
        "77ce24cb58228fbb8aa041425bb1050850ac19177686ea6e0f41a70416f56fdb",
    ),
    (
        "fontdue",
        "0.9.5",
        "e796cb6894e6418daacea84b28dd4f98d3b32c74d5bb452ba1ecfbf5ad8e84ca",
    ),
    (
        "futures-core",
        "0.3.34",
        "92d699e522242e69e3003b94ecc1f960f3a5e015aa7c5d7486e65ad01dd94f5e",
    ),
    (
        "futures-task",
        "0.3.34",
        "cd417de3d1d015fc3bfd2b1ea46dfc7bab72ef86f1cc7cc9c78e728b34a6d1fd",
    ),
    (
        "futures-util",
        "0.3.34",
        "0d50a92467f8ba5dd6e3ee5d4bd04d73ab2e4e1c44474a0674821dfce14b79bc",
    ),
    (
        "gl_generator",
        "0.14.0",
        "1a95dfc23a2b4a9a2f5ab41d194f8bfda3cabec42af4e39f08c339eb2a0c124d",
    ),
    (
        "glow",
        "0.18.0",
        "263218b0ba2b0715c3370fb04674f5f8aa331594b521c94ff0a8e4a8472d1386",
    ),
    (
        "glutin_wgl_sys",
        "0.6.1",
        "2c4ee00b289aba7a9e5306d57c2d05499b2e5dc427f84ac708bd2c090212cf3e",
    ),
    (
        "gpu-allocator",
        "0.28.0",
        "51255ea7cfaadb6c5f1528d43e92a82acb2b96c43365989a28b2d44ee38f8795",
    ),
    (
        "half",
        "2.7.1",
        "6ea2d84b969582b4b1864a92dc5d27cd2b77b622a8d79306834f1be5ba20d84b",
    ),
    (
        "hashbrown",
        "0.16.1",
        "841d1cc9bed7f9236f321df977030373f4a4163ae1a7dbfe1a51a2c1a51d9100",
    ),
    (
        "hashbrown",
        "0.17.2",
        "735eaa21a6a5ffb2e84362faaeb90c05ba8e19797ca30428478cb6ea3a4921bc",
    ),
    (
        "indexmap",
        "2.15.0",
        "79f7d9f3c5adb32b20c91a75e49ba642d67cf8a0c3df7432e685f2bfefa14b78",
    ),
    (
        "jni-sys",
        "0.3.1",
        "41a652e1f9b6e0275df1f15b32661cf0d4b78d4d87ddec5e0c3c20f097433258",
    ),
    (
        "jni-sys",
        "0.4.1",
        "c6377a88cb3910bee9b0fa88d4f42e1d2da8e79915598f65fb0c7ee14c878af2",
    ),
    (
        "jni-sys-macros",
        "0.4.1",
        "38c0b942f458fe50cdac086d2f946512305e5631e720728f2a61aabcd47a6264",
    ),
    (
        "js-sys",
        "0.3.108",
        "33915f1f0a132c7128a9498205a2a52446ad796544e3e3b95dda059c48b7a849",
    ),
    (
        "khronos-egl",
        "6.0.0",
        "6aae1df220ece3c0ada96b8153459b67eebe9ae9212258bb0134ae60416fdf76",
    ),
    (
        "khronos_api",
        "3.1.0",
        "e2db585e1d738fc771bf08a151420d3ed193d9d895a36df7f6f8a9456b911ddc",
    ),
    (
        "libc",
        "0.2.192",
        "8cccbe505377e09edd634cc071be482879f2a2c6e8503a71693da34dba924308",
    ),
    (
        "libloading",
        "0.8.9",
        "d7c4b02199fee7c5d21a5ae7d8cfa79a6ef5bb2fc834d6e9058e89c825efdc55",
    ),
    (
        "libm",
        "0.2.16",
        "b6d2cec3eae94f9f509c767b45932f1ada8350c4bdb85af2fcab4a3c14807981",
    ),
    (
        "litrs",
        "1.1.0",
        "02b614978e47ce529faee66579f2b2fe19c94aa96d910a6a9a8043b2b02d8175",
    ),
    (
        "lock_api",
        "0.4.14",
        "224399e74b87b5f3557511d98dff8b14089b3dadafcab6bb93eab67d3aace965",
    ),
    (
        "log",
        "0.4.35",
        "5d15f86d12da44cd8d4ec3c73984537eb7f4cadcb9776a575a0a8a05ca11005c",
    ),
    (
        "macro_rules_attribute",
        "0.2.3",
        "b3ae8f6d608c795738406608304d30a2dfbdc8e58e44f7ba43236da5208ded3c",
    ),
    (
        "macro_rules_attribute-proc_macro",
        "0.2.3",
        "fc04a4c58212d57930a24bf47d3fa87485264a3a054e9c10e042eb373573ad3c",
    ),
    (
        "miniz_oxide",
        "0.9.1",
        "b63fbc4a50860e98e7b2aa7804ded1db5cbc3aff9193adaff57a6931bf7c4b4c",
    ),
    (
        "naga",
        "31.0.1",
        "17ba9a16a6cd50901d4f029de1ad351bd014bcc23d883c66f1911b0f27b7f508",
    ),
    (
        "naga-types",
        "31.0.1",
        "2428c828d90a9e4a88a0ad1a1e963136a5ae7e852c3bd9c120d6e0cdafa80cc3",
    ),
    (
        "ndk-sys",
        "0.6.0+11769913",
        "ee6cda3051665f1fb8d9e08fc35c96d5a244fb1be711a03b71118828afc9a873",
    ),
    (
        "num-traits",
        "0.2.19",
        "071dfc062690e90b734c0b2273ce72ad0ffa95f0c74596bc250dcfd960262841",
    ),
    (
        "objc2",
        "0.6.5",
        "08849bbd4767dfae9457696856ae1c84fe4e0281bbe4a7abff2d0e06fb7981f8",
    ),
    (
        "objc2-core-foundation",
        "0.3.2",
        "2a180dd8642fa45cdb7dd721cd4c11b1cadd4929ce112ebd8b9f5803cc79d536",
    ),
    (
        "objc2-core-graphics",
        "0.3.2",
        "e022c9d066895efa1345f8e33e584b9f958da2fd4cd116792e15e07e4720a807",
    ),
    (
        "objc2-encode",
        "4.1.0",
        "ef25abbcd74fb2609453eb695bd2f860d389e457f67dc17cafc8b8cbc89d0c33",
    ),
    (
        "objc2-foundation",
        "0.3.2",
        "e3e0adef53c21f888deb4fa59fc59f7eb17404926ee8a6f59f5df0fd7f9f3272",
    ),
    (
        "objc2-io-surface",
        "0.3.2",
        "180788110936d59bab6bd83b6060ffdfffb3b922ba1396b312ae795e1de9d81d",
    ),
    (
        "objc2-metal",
        "0.3.2",
        "a0125f776a10d00af4152d74616409f0d4a2053a6f57fa5b7d6aa2854ac04794",
    ),
    (
        "objc2-quartz-core",
        "0.3.2",
        "96c1358452b371bf9f104e21ec536d37a650eb10f7ee379fff67d2e08d537f1f",
    ),
    (
        "once_cell",
        "1.21.4",
        "9f7c3e4beb33f85d45ae3e3a1792185706c8e16d043238c593331cc7cd313b50",
    ),
    (
        "ordered-float",
        "5.5.1",
        "7f59006ce1e204c30956638535b74d317bca99477b9356dfaec54c37f6f600ab",
    ),
    (
        "parking_lot",
        "0.12.5",
        "93857453250e3077bd71ff98b6a65ea6621a19bb0f559a85248955ac12c45a1a",
    ),
    (
        "parking_lot_core",
        "0.9.12",
        "2621685985a2ebf1c516881c026032ac7deafcda1a2c9b7850dc81e3dfcb64c1",
    ),
    (
        "pastey",
        "0.2.4",
        "7a28d003a040eac4d70a6c40185593e79451f27a6e870dcdfb90b53fa7b2083b",
    ),
    (
        "pin-project-lite",
        "0.2.19",
        "f120c8d5021b34abd2f2ffd7ee96687cbcd6c54a3e68d86b6169f4a5cd480ffe",
    ),
    (
        "pkg-config",
        "0.3.34",
        "f6b464fbc74e149a392436b17d523f769e057cb6877f6a5c4618bc6f11800548",
    ),
    (
        "portable-atomic",
        "1.15.0",
        "05c8b63e8d9609db387f0324918f81d68fe27748f084ef092fb35954d0539a85",
    ),
    (
        "portable-atomic-util",
        "0.2.8",
        "10ab3eb7f3becc3a1cbc4f2c6f20267996cfc1a6467a873763411b136a122715",
    ),
    (
        "presser",
        "0.3.1",
        "e8cf8e6a8aa66ce33f63993ffc4ea4271eb5b0530a9002db8455ea6050c77bfa",
    ),
    (
        "proc-macro2",
        "1.0.112",
        "98498feb02bb59e43915480cf71e8e2f2fa2e787c29705f563aab7b4a7916263",
    ),
    (
        "profiling",
        "1.0.18",
        "3d595e54a326bc53c1c197b32d295e14b169e3cfeaa8dc82b529f947fba6bcf5",
    ),
    (
        "quote",
        "1.0.47",
        "1fbf4db142a473a8d80c26bbf18454ed458bf8d26c8219c331daecfdbd079001",
    ),
    (
        "range-alloc",
        "0.1.5",
        "ca45419789ae5a7899559e9512e58ca889e41f04f1f2445e9f4b290ceccd1d08",
    ),
    (
        "raw-window-handle",
        "0.6.2",
        "20675572f6f24e9e76ef639bc5552774ed45f1c30e2951e1e99c59888861c539",
    ),
    (
        "raw-window-metal",
        "1.1.0",
        "40d213455a5f1dc59214213c7330e074ddf8114c9a42411eb890c767357ce135",
    ),
    (
        "redox_syscall",
        "0.5.18",
        "ed2bf2547551a7053d6fdfafda3f938979645c44812fbfcda098faae3f1a362d",
    ),
    (
        "renderdoc-sys",
        "1.1.0",
        "19b30a45b0cd0bcca8037f3d0dc3421eaf95327a17cad11964fb8179b4fc4832",
    ),
    (
        "rustc-hash",
        "1.1.0",
        "08d43f7aa6b08d49f382cde6a7982047c3426db949b1424bc4b7ec9ae12c6ce2",
    ),
    (
        "rustversion",
        "1.0.23",
        "cf54715a573b99ac80df0bc206da022bcd442c974952c7b9720069370852e21f",
    ),
    (
        "scopeguard",
        "1.2.0",
        "94143f37725109f92c262ed2cf5e59bce7498c01bcc1502d7b9afe439a4e9f49",
    ),
    (
        "serde",
        "1.0.230",
        "8437a8b4601ee770ce0c773480d21c760ee62f8fd64acfa662c4ab70a984f7a9",
    ),
    (
        "serde_core",
        "1.0.230",
        "10d1b8f4d9b0d838d1d99669695e4f1624eee663c864b8082bf19e9ee97d9d28",
    ),
    (
        "serde_derive",
        "1.0.230",
        "b0ae7ca74a3d1f19b1f0505dd53c9be96d8f4b54175516764124da7422cfb85e",
    ),
    (
        "slab",
        "0.4.12",
        "0c790de23124f9ab44544d7ac05d60440adc586479ce501c1d6d7da3cd8c9cf5",
    ),
    (
        "slotmap",
        "1.1.1",
        "bdd58c3c93c3d278ca835519292445cb4b0d4dc59ccfdf7ceadaab3f8aeb4038",
    ),
    (
        "smallvec",
        "1.16.7",
        "a45c9b37f353e2af7d6d19bee9af91fb0c46dec0cdf92fa014e882ee916cb56b",
    ),
    (
        "spirv",
        "0.4.0+sdk-1.4.341.0",
        "d9571ea910ebd84c86af4b3ed27f9dbdc6ad06f17c5f96146b2b671e2976744f",
    ),
    (
        "static_assertions",
        "1.1.0",
        "a2eb9349b6444b326872e140eb1cf5e7c522154d69e7a0ffb0fb81c06b37543f",
    ),
    (
        "syn",
        "2.0.119",
        "872831b642d1a07999a962a351ed35b955ea2cfc8f3862091e2a240a84f17297",
    ),
    (
        "syn",
        "3.0.10",
        "4ae9ccbea3a7b0b09443036490c8f34a8b1b760fd345e5c0dae0aac718faea79",
    ),
    (
        "termcolor",
        "1.4.1",
        "06794f8f6c5c898b3275aebefa6b8a1cb24cd2c6c79397ab15774837a0bc5755",
    ),
    (
        "thiserror",
        "2.0.24",
        "c21300cb2a837045128c2d4c73955e9e85128ad08d789c1b41c24ee1b116d8d6",
    ),
    (
        "thiserror-impl",
        "2.0.24",
        "a34eeede7ab47a68da2c8682932c532f95f05d48040854615b1abea0beb3f2a1",
    ),
    (
        "tokio",
        "1.55.0",
        "ecb21a858e7bdbe77dd1bc4a733743458aa1264d26f127ee7de297c57de2af1e",
    ),
    (
        "ttf-parser",
        "0.25.1",
        "d2df906b07856748fa3f6e0ad0cbaa047052d4a7dd609e231c4f72cee8c36f31",
    ),
    (
        "unicode-ident",
        "1.0.27",
        "a2c754d6c33795a1c324727428e5a7dedb5b06195f9890bdbcba760d3e246563",
    ),
    (
        "unicode-width",
        "0.2.3",
        "ca718471876992059f251e33aafc334346ada08042b7661dd1fe313a9bced557",
    ),
    (
        "version_check",
        "0.9.5",
        "0b928f33d975fc6ad9f86c8f283853ad26bdd5b10b7f1542aa2fa15e2289105a",
    ),
    (
        "wasm-bindgen",
        "0.2.131",
        "18e5f814917065b8ddd19846d13f505774b4a5467eecb0bbe8d4b09212855868",
    ),
    (
        "wasm-bindgen-futures",
        "0.4.81",
        "251b574f4957d9436b8af2536b4a26570593b4d752187881b07d9e231d5e608c",
    ),
    (
        "wasm-bindgen-macro",
        "0.2.131",
        "d872aa2e0562d356030319721e531a8ed7d9a5993665fdbec34164f39b91b1a8",
    ),
    (
        "wasm-bindgen-macro-support",
        "0.2.131",
        "7ee02243e690d838d8614750216a99a50c90d06273916bfe0fc863c708b95fe1",
    ),
    (
        "wasm-bindgen-shared",
        "0.2.131",
        "dade1fafdb9d96e4fe7a4797eab844745770c213fed7782d44f9315167bc87b4",
    ),
    (
        "wayland-sys",
        "0.31.11",
        "d8eab23fefc9e41f8e841df4a9c707e8a8c4ed26e944ef69297184de2785e3be",
    ),
    (
        "web-sys",
        "0.3.108",
        "9c9d4be7b2cd23cc3846041f92aad9858065ac34a8c384770c82e5f6a5a2f937",
    ),
    (
        "wgpu",
        "31.0.1",
        "317ad7329421c30fe5a69a906f730dc07af8a20df6341d9289fcff9af7a9b4cf",
    ),
    (
        "wgpu-core",
        "31.0.1",
        "6db6d9be1e22e62742c9471baaa551f6a24accc60ae49deb1c57e43555072827",
    ),
    (
        "wgpu-core-deps-apple",
        "31.0.1",
        "a7e39e024e1959e515a4f8d25a9b5210e0dc241d9fba1db8d1dd627dfa3f5b58",
    ),
    (
        "wgpu-core-deps-emscripten",
        "31.0.1",
        "dbc2a9ba7de68873a70ed524f73df471bd8feab47c60993cd265a397972f8dee",
    ),
    (
        "wgpu-core-deps-linux-android-bsd",
        "31.0.1",
        "6678f1b473c26671bcf09fe0e751e56e99a474292e5db391d4fbd459840c520b",
    ),
    (
        "wgpu-core-deps-wasm",
        "31.0.1",
        "87cd8f624ff9d4f905655470cce53738d745f59d68ed8da1909ffbe4e4ae39d7",
    ),
    (
        "wgpu-core-deps-windows",
        "31.0.1",
        "e74fbf1552b6da5fde02f849a941b88f3758e739f1a4d28eef9a5bce03b7a0c9",
    ),
    (
        "wgpu-hal",
        "31.0.1",
        "97ba5a341557bbb85a670e1f710ea500d069013d4add5b23eea7548a3755e2db",
    ),
    (
        "wgpu-naga-bridge",
        "31.0.1",
        "c4f06350741a4f03d1e075819766f5424b5fd5dafa7b3d150db2d1bda3901229",
    ),
    (
        "wgpu-sync",
        "31.0.1",
        "3d69b34b28350a5c6690d7023ebf72be32c9d1abed381045a0b6bdc067f20ba8",
    ),
    (
        "wgpu-types",
        "31.0.1",
        "0862eb6089dfbf04cf0a669346e700bd80299dba6c523c648b0d3fa57b155878",
    ),
    (
        "winapi-util",
        "0.1.11",
        "c2a7b1c03c876122aa43f3020e6c3c3ee5c05081c9a00739faf7503aeba10d22",
    ),
    (
        "windows",
        "0.62.2",
        "527fadee13e0c05939a6a05d5bd6eec6cd2e3dbd648b9f8e447c6518133d8580",
    ),
    (
        "windows-collections",
        "0.3.2",
        "23b2d95af1a8a14a3c7367e1ed4fc9c20e0a26e79551b1454d72583c97cc6610",
    ),
    (
        "windows-core",
        "0.62.2",
        "b8e83a14d34d0623b51dce9581199302a221863196a1dde71a7663a4c2be9deb",
    ),
    (
        "windows-future",
        "0.3.2",
        "e1d6f90251fe18a279739e78025bd6ddc52a7e22f921070ccdc67dde84c605cb",
    ),
    (
        "windows-implement",
        "0.60.2",
        "053e2e040ab57b9dc951b72c264860db7eb3b0200ba345b4e4c3b14f67855ddf",
    ),
    (
        "windows-interface",
        "0.59.3",
        "3f316c4a2570ba26bbec722032c4099d8c8bc095efccdc15688708623367e358",
    ),
    (
        "windows-link",
        "0.2.1",
        "f0805222e57f7521d6a62e36fa9163bc891acd422f971defe97d64e70d0a4fe5",
    ),
    (
        "windows-numerics",
        "0.3.1",
        "6e2e40844ac143cdb44aead537bbf727de9b044e107a0f1220392177d15b0f26",
    ),
    (
        "windows-result",
        "0.4.1",
        "7781fa89eaf60850ac3d2da7af8e5242a5ea78d1a11c49bf2910bb5a73853eb5",
    ),
    (
        "windows-strings",
        "0.5.1",
        "7837d08f69c77cf6b07689544538e017c1bfcf57e34b4c0ff58e6c2cd3b37091",
    ),
    (
        "windows-sys",
        "0.61.2",
        "ae137229bcbd6cdf0f7b80a31df61766145077ddf49416a728b02cb3921ff3fc",
    ),
    (
        "windows-threading",
        "0.2.1",
        "3949bd5b99cafdf1c7ca86b43ca564028dfe27d66958f2470940f73d86d75b37",
    ),
    (
        "xml-rs",
        "0.8.29",
        "e450f9b2ed1dff33c94c12589a87338689467b9c4f5d8a5710bd09a847d2c8a7",
    ),
    (
        "zerocopy",
        "0.8.66",
        "cba8a86aee14fc8cc6c208af60854b3d4ab7185a9a369a12c648faa2716ff42a",
    ),
    (
        "zerocopy-derive",
        "0.8.66",
        "f89bca3b96ceb3cfcb4572790402f977442270d252b9a8504ebc258760c55f94",
    ),
];

/// One external package parsed from Cargo.lock.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LockedPackage {
    pub name: String,
    pub version: String,
    pub checksum: String,
}

/// Parse external (sourced) packages out of Cargo.lock text.
/// Fail-closed: a sourced package without a checksum is an error,
/// as is a malformed package block.
pub fn parse_lock_external(lock: &str) -> Result<Vec<LockedPackage>, String> {
    let mut out = Vec::new();
    for block in lock.split("[[package]]").skip(1) {
        let field = |key: &str| -> Option<String> {
            block.lines().find_map(|l| {
                l.trim()
                    .strip_prefix(key)
                    .and_then(|r| r.trim().strip_prefix('='))
                    .map(|r| r.trim().trim_matches('"').to_string())
            })
        };
        let name = field("name").ok_or("Cargo.lock package without name")?;
        let version = field("version").ok_or("Cargo.lock package without version")?;
        if field("source").is_none() {
            continue; // workspace crate: ours, not supply chain
        }
        let checksum = field("checksum")
            .filter(|c| c.len() == 64 && c.chars().all(|c| c.is_ascii_hexdigit()))
            .ok_or_else(|| format!("external package {name} {version} has no valid checksum"))?;
        out.push(LockedPackage {
            name,
            version,
            checksum,
        });
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// External packages in `lock` that are not in the reviewed set
/// (new crate, version bump, or checksum change all count).
pub fn unreviewed_external(lock: &str) -> Result<Vec<LockedPackage>, String> {
    let locked = parse_lock_external(lock)?;
    Ok(locked
        .into_iter()
        .filter(|p| {
            !REVIEWED_EXTERNAL
                .iter()
                .any(|&(n, v, c)| n == p.name && v == p.version && c == p.checksum)
        })
        .collect())
}

/// Reviewed build-time execution inventory (round 122, cargo
/// residual): every external package that can execute code on the
/// build host — `build.rs` custom-build targets (29) and
/// proc-macro crates (12), 41 rows / 40 packages measured from
/// `cargo metadata --locked --offline`. Cargo has no shipped
/// build-script sandbox, so the defence is pinning this exact
/// inventory: a new build script or proc-macro is a security
/// review, never a silent version bump. Lesson builds fail
/// closed on any inventory drift before cargo runs them.
pub const REVIEWED_BUILD_EXECUTION: &[(&str, &str, &str)] = &[
    ("ash", "0.38.0+1.3.281", "build-script"),
    ("bytemuck_derive", "1.12.1", "proc-macro"),
    ("crossbeam-utils", "0.8.23", "build-script"),
    ("crunchy", "0.2.4", "build-script"),
    ("document-features", "0.2.12", "proc-macro"),
    ("glutin_wgl_sys", "0.6.1", "build-script"),
    ("jni-sys", "0.3.1", "build-script"),
    ("jni-sys-macros", "0.4.1", "proc-macro"),
    ("khronos-egl", "6.0.0", "build-script"),
    ("khronos_api", "3.1.0", "build-script"),
    ("libc", "0.2.192", "build-script"),
    ("libm", "0.2.16", "build-script"),
    ("macro_rules_attribute-proc_macro", "0.2.3", "proc-macro"),
    ("naga", "31.0.1", "build-script"),
    ("num-traits", "0.2.19", "build-script"),
    ("objc2", "0.6.5", "build-script"),
    ("parking_lot_core", "0.9.12", "build-script"),
    ("pastey", "0.2.4", "proc-macro"),
    ("portable-atomic", "1.15.0", "build-script"),
    ("portable-atomic-util", "0.2.8", "build-script"),
    ("proc-macro2", "1.0.112", "build-script"),
    ("quote", "1.0.47", "build-script"),
    ("rustversion", "1.0.23", "build-script"),
    ("rustversion", "1.0.23", "proc-macro"),
    ("serde", "1.0.230", "build-script"),
    ("serde_core", "1.0.230", "build-script"),
    ("serde_derive", "1.0.230", "proc-macro"),
    ("slotmap", "1.1.1", "build-script"),
    ("thiserror", "2.0.24", "build-script"),
    ("thiserror-impl", "2.0.24", "proc-macro"),
    ("wasm-bindgen", "0.2.131", "build-script"),
    ("wasm-bindgen-macro", "0.2.131", "proc-macro"),
    ("wasm-bindgen-shared", "0.2.131", "build-script"),
    ("wayland-sys", "0.31.11", "build-script"),
    ("wgpu", "31.0.1", "build-script"),
    ("wgpu-core", "31.0.1", "build-script"),
    ("wgpu-hal", "31.0.1", "build-script"),
    ("windows-implement", "0.60.2", "proc-macro"),
    ("windows-interface", "0.59.3", "proc-macro"),
    ("zerocopy", "0.8.66", "build-script"),
    ("zerocopy-derive", "0.8.66", "proc-macro"),
];

/// Build-execution inventory parsed from `cargo metadata` JSON:
/// (name, version, kind) for every non-workspace package with a
/// custom-build or proc-macro target, sorted. Fail-closed on
/// malformed metadata.
pub fn build_execution_inventory(
    metadata_json: &str,
) -> Result<Vec<(String, String, String)>, String> {
    let meta = crate::mcp::parse_json(metadata_json)?;
    let workspace: Vec<&str> = match meta.get("workspace_members") {
        Some(crate::mcp::Json::Arr(items)) => items.iter().filter_map(|i| i.as_str()).collect(),
        _ => return Err("cargo metadata: workspace_members missing".into()),
    };
    let packages = match meta.get("packages") {
        Some(crate::mcp::Json::Arr(items)) => items,
        _ => return Err("cargo metadata: packages missing".into()),
    };
    let mut out = Vec::new();
    for pkg in packages {
        let id = pkg.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if workspace.contains(&id) {
            continue;
        }
        let name = pkg
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or("cargo metadata: package without name")?;
        let version = pkg
            .get("version")
            .and_then(|v| v.as_str())
            .ok_or("cargo metadata: package without version")?;
        if let Some(crate::mcp::Json::Arr(targets)) = pkg.get("targets") {
            for target in targets {
                if let Some(crate::mcp::Json::Arr(kinds)) = target.get("kind") {
                    for kind in kinds.iter().filter_map(|k| k.as_str()) {
                        let label = match kind {
                            "custom-build" => "build-script",
                            "proc-macro" => "proc-macro",
                            _ => continue,
                        };
                        out.push((name.to_string(), version.to_string(), label.to_string()));
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Inventory rows not in the reviewed set (new build script,
/// new proc-macro, or version drift all count).
pub fn unreviewed_build_execution(
    metadata_json: &str,
) -> Result<Vec<(String, String, String)>, String> {
    Ok(build_execution_inventory(metadata_json)?
        .into_iter()
        .filter(|(n, v, k)| {
            !REVIEWED_BUILD_EXECUTION
                .iter()
                .any(|&(rn, rv, rk)| rn == n && rv == v && rk == k)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_set_matches_shipped_lock() {
        let lock = include_str!("../../../Cargo.lock");
        let locked = parse_lock_external(lock).unwrap();
        assert_eq!(locked.len(), REVIEWED_EXTERNAL.len());
        assert!(unreviewed_external(lock).unwrap().is_empty());
    }

    #[test]
    fn tampered_lock_fails_closed() {
        let lock = include_str!("../../../Cargo.lock");
        // Version bump of one crate must be flagged.
        let bumped = lock.replacen("version = \"2.0.1\"", "version = \"9.9.9\"", 1);
        assert_ne!(bumped, lock);
        assert!(!unreviewed_external(&bumped).unwrap().is_empty());
        // A brand-new external crate must be flagged.
        let added = format!(
            "{lock}\n[[package]]\nname = \"evil\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"{}\"\n",
            "a".repeat(64)
        );
        let bad = unreviewed_external(&added).unwrap();
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].name, "evil");
        // Sourced package without checksum is an error, not a pass.
        let nocheck = "[[package]]\nname = \"x\"\nversion = \"1\"\nsource = \"registry+https://example.invalid\"\n";
        assert!(parse_lock_external(nocheck).is_err());
    }

    #[test]
    fn build_execution_inventory_pinned_and_fail_closed() {
        // Pinned rows are a subset of the reviewed external set.
        for &(n, v, k) in REVIEWED_BUILD_EXECUTION {
            assert!(k == "build-script" || k == "proc-macro", "{n} {k}");
            assert!(
                REVIEWED_EXTERNAL
                    .iter()
                    .any(|&(rn, rv, _)| rn == n && rv == v),
                "{n} {v} not in reviewed external set"
            );
        }
        assert_eq!(
            REVIEWED_BUILD_EXECUTION
                .iter()
                .filter(|&&(_, _, k)| k == "build-script")
                .count(),
            29
        );
        assert_eq!(
            REVIEWED_BUILD_EXECUTION
                .iter()
                .filter(|&&(_, _, k)| k == "proc-macro")
                .count(),
            12
        );
        // Synthetic metadata: workspace build script excluded,
        // reviewed external accepted, new proc-macro flagged.
        let meta = r#"{"workspace_members":["viz 0.1.0"],"packages":[
            {"id":"viz 0.1.0","name":"viz","version":"0.1.0","targets":[{"kind":["custom-build"]}]},
            {"id":"wgpu 31.0.1","name":"wgpu","version":"31.0.1","targets":[{"kind":["lib"]},{"kind":["custom-build"]}]},
            {"id":"evil 1.0.0","name":"evil","version":"1.0.0","targets":[{"kind":["proc-macro"]}]}
        ]}"#;
        let bad = unreviewed_build_execution(meta).unwrap();
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].0, "evil");
        assert!(build_execution_inventory("{}").is_err());
        assert!(build_execution_inventory("not json").is_err());
    }
}
