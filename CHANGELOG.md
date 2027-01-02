# Changelog

All notable changes to this project will be documented in this file.

## [0.67.1] - 2027-01-02

### 🐛 Bug Fixes

- **deploy:** harden source publication ([fa0f42b](https://github.com/ONREZA/nrz-cli/commit/fa0f42bed7de1c3c0a82247cfa372197f6b1e7a8))

## [0.67.0] - 2026-12-30

### ✨ Features

- **cli:** show domain address changes (#40) ([020384c](https://github.com/ONREZA/nrz-cli/commit/020384c864472de0e01581b1b4dfa4c6949c430f))

## [0.66.0] - 2026-12-28

### ✨ Features

- **cli:** pack EROFS and track edge activation ([cfaeffd](https://github.com/ONREZA/nrz-cli/commit/cfaeffdd139aee8ec9bf1e50a5ce5d7fe236010c))

## [0.65.0] - 2026-12-28

### ✨ Features

- **cli:** manage workspace access and approvals ([927c7fd](https://github.com/ONREZA/nrz-cli/commit/927c7fd611ceaf52f9e4cb857c6407401459c838))

## [0.64.0] - 2026-12-27

### ✨ Features

- **cli:** recover uploads and diagnose edge paths ([be48f70](https://github.com/ONREZA/nrz-cli/commit/be48f70ed92e578cafba104a8ef8379c1a2e328c))

## [0.63.0] - 2026-12-26

### ✨ Features

- **db:** list available binding targets ([d5555cb](https://github.com/ONREZA/nrz-cli/commit/d5555cb1235b16e962342c2fdacd67e9575bdfee))

## [0.62.3] - 2026-12-25

### 🐛 Bug Fixes

- **db:** wait for credential route readiness ([5af1528](https://github.com/ONREZA/nrz-cli/commit/5af15288da8aa0ceedc13f3a36c5e1517b5c87b3))

## [0.62.2] - 2026-12-24

### 🐛 Bug Fixes

- **db:** handle postgres route transitions ([2aa0c68](https://github.com/ONREZA/nrz-cli/commit/2aa0c683ddc3131bc4ca1337fae5352298a74634))

## [0.62.1] - 2026-12-24

### 🐛 Bug Fixes

- **deploy:** wait for published DNS before verifying a live deployment ([5220e4d](https://github.com/ONREZA/nrz-cli/commit/5220e4de214d1cf4042199c95f450d50fd1203e6))

## [0.62.0] - 2026-12-24

### 📚 Documentation

- **cli:** mark 0.62.0 migration steps ([1b481bf](https://github.com/ONREZA/nrz-cli/commit/1b481bfad6f7d2212663d4fd7754e0cb920d6533))
- **cli:** explain kaiki command upgrades ([c2aa341](https://github.com/ONREZA/nrz-cli/commit/c2aa34183b8f75599eca8c306ce65c557905a993))
- **cli:** explain product fork upgrades ([68ccd13](https://github.com/ONREZA/nrz-cli/commit/68ccd1326cb380e91fe11873a5a3a9846eee5025))

### 🐛 Bug Fixes

- **cli:** align kaiki and policy responses ([27e6199](https://github.com/ONREZA/nrz-cli/commit/27e6199b1c7ec4f165bf937ffd90d9858fcb75e7))
- **cli:** align product forks with kaiki v2 ([fbc9c2f](https://github.com/ONREZA/nrz-cli/commit/fbc9c2fa0093d9477b672ce160389bc9a247430e))

### ✨ Features

- **cli:** control concurrent service instances ([5765f49](https://github.com/ONREZA/nrz-cli/commit/5765f490a579caa9b6480bfb4c6ddda3fe6d2d5f))

## [0.61.5] - 2026-12-21

### 🔧 Changed

- **deps:** refresh Python toolchain pins ([4f7c7ea](https://github.com/ONREZA/nrz-cli/commit/4f7c7ea813180c9ede568211e1ec7574d0c23dc1))
- **deps:** refresh shared iroh forks ([475c97b](https://github.com/ONREZA/nrz-cli/commit/475c97b12b62bd8bddb8255d7791a398ae2860aa))

### 🐛 Bug Fixes

- **ci:** use pinned tools for cargo tests ([101991f](https://github.com/ONREZA/nrz-cli/commit/101991f38018053877410b4210d3abfac9662b98))

## [0.61.4] - 2026-12-21

### 🐛 Bug Fixes

- **build:** pin signed Functions runtime for Bun 1.5.0 ([72e7eeb](https://github.com/ONREZA/nrz-cli/commit/72e7eeb1183b363309b9b4c51bc8fc1800110cee))

## [0.61.3] - 2026-12-20

### 🐛 Bug Fixes

- **build:** align Bun targets with 1.5.0 ([312ecdd](https://github.com/ONREZA/nrz-cli/commit/312ecdda78866f5da78d0e69d1512699a034096b))

## [0.61.2] - 2026-12-18

### 🐛 Bug Fixes

- **deploy:** recover interrupted source transfers ([0739c96](https://github.com/ONREZA/nrz-cli/commit/0739c96a822a1aa749d8bcd8742c593e8e6698d9))

## [0.61.1] - 2026-12-17

### 🐛 Bug Fixes

- **deploy:** reconcile interrupted source opens ([44d7874](https://github.com/ONREZA/nrz-cli/commit/44d78747702e57c31091898192b02c1ac0601409))
- **db:** request direct kaiki connections ([1a01489](https://github.com/ONREZA/nrz-cli/commit/1a014890b5d672af8b52a310252452699f427d01))

## [0.61.0] - 2026-12-14

### ✨ Features

- **db:** support pooled Kaiki connections ([4bf0c8d](https://github.com/ONREZA/nrz-cli/commit/4bf0c8d180f69f5e8cdfdd20dcbb90fcfd969216))

## [0.60.0] - 2026-12-13

### ♻️ Changed

- **cli:** use canonical product identifiers ([5798597](https://github.com/ONREZA/nrz-cli/commit/57985972fe370fd75e123c5917cc6dd4ac282b62))

### 🐛 Bug Fixes

- **build:** preserve retained bun dependencies ([2dbcb7b](https://github.com/ONREZA/nrz-cli/commit/2dbcb7bf0f2efede3fcb4fab65f0d3844d21264f))

## [0.59.1] - 2026-12-12

### 🐛 Bug Fixes

- **cli:** pin the signed functions runtime ([b976e56](https://github.com/ONREZA/nrz-cli/commit/b976e56eb0e7ba26dfb2dc8f9bf4fe28bacc2fe0))

## [0.59.0] - 2026-12-12

### ✨ Features

- **cli:** resume inactive hobby workspaces ([210013e](https://github.com/ONREZA/nrz-cli/commit/210013e3c86aab07b70ba87ea9af5c2bffe5760f))

## [0.58.1] - 2026-12-12

### 🐛 Bug Fixes

- **deploy:** retry stalled QUIC handshakes ([93e282f](https://github.com/ONREZA/nrz-cli/commit/93e282f36827cd6893360036ba60f0e97d9ef84e))

## [0.58.0] - 2026-12-12

### ✨ Features

- **cli:** explain and publish scoped edge rules ([2304780](https://github.com/ONREZA/nrz-cli/commit/2304780d5e4f0ba038f004be376e9d1488f3f9d1))

## [0.57.8] - 2026-12-12

### 🐛 Bug Fixes

- **build:** preserve Next.js standalone assets ([1b17e70](https://github.com/ONREZA/nrz-cli/commit/1b17e7046e6d1473655905d57d96ee5dabd908be))

## [0.57.7] - 2026-12-10

### 🔧 Changed

- **build:** update native source transport ([d23f9d1](https://github.com/ONREZA/nrz-cli/commit/d23f9d12d91377e053ee0822e07290a8c4199331))

## [0.57.6] - 2026-12-08

### 🐛 Bug Fixes

- **deploy:** preserve hosted source intent ([2d0f8f3](https://github.com/ONREZA/nrz-cli/commit/2d0f8f3e3a5baf31b26ddbf25e84ad250ae26261))

## [0.57.5] - 2026-12-08

### 🐛 Bug Fixes

- **deploy:** expose deploy-set environment ([43b9224](https://github.com/ONREZA/nrz-cli/commit/43b9224e36453c1ade3cb15be9b7e2c6f1cb119d))

## [0.57.4] - 2026-12-08

### 🐛 Bug Fixes

- **deploy:** skip static npm build preset ([ccbf0a6](https://github.com/ONREZA/nrz-cli/commit/ccbf0a6d2980a39306b79317251f31eb8dfd4f45))

## [0.57.3] - 2026-12-08

### 🐛 Bug Fixes

- **deploy:** skip static preset installation ([04af8a7](https://github.com/ONREZA/nrz-cli/commit/04af8a77134f6643b761f91520b320f797277dc4))

## [0.57.2] - 2026-12-08

### 🐛 Bug Fixes

- **deploy:** reduce activation wait latency ([b011e20](https://github.com/ONREZA/nrz-cli/commit/b011e20a837470926ae170ce7844390de2f82052))

## [0.57.1] - 2026-12-07

### 🐛 Bug Fixes

- **deploy:** resolve source publication failures ([8523811](https://github.com/ONREZA/nrz-cli/commit/85238115b7ba04beacf5e76471982aa2b05d986e))

## [0.57.0] - 2026-12-07

### ✨ Features

- **kv:** manage workspace attachments and data ([459d8f7](https://github.com/ONREZA/nrz-cli/commit/459d8f7fd9ba0a749491f0abbfe7f3d99d6e82d6))

## [0.56.1] - 2026-12-04

### 🐛 Bug Fixes

- **deploy:** bound source connection recovery ([a3ea22f](https://github.com/ONREZA/nrz-cli/commit/a3ea22f0f6eb5f9a826661a5c214c89de02ac3b9))

## [0.56.0] - 2026-12-03

### ✨ Features

- **cli:** resolve scoped workspace identities ([8d0a908](https://github.com/ONREZA/nrz-cli/commit/8d0a908534e5173ccc11399a9d2b6f434fe76020))

## [0.55.0] - 2026-12-01

### ✨ Features

- **db:** add postgres version to create ([01a536b](https://github.com/ONREZA/nrz-cli/commit/01a536bec1a278e066d83dcc6da19dbb876858e8))

## [0.54.3] - 2026-12-01

### 🐛 Bug Fixes

- **deploy:** preserve set admission denials ([3257023](https://github.com/ONREZA/nrz-cli/commit/3257023b48c2e0e6df870ab5d267c145292734c9))

## [0.54.2] - 2026-11-30

### 🔧 Changed

- Merge pull request #35 from ONREZA/fix/iroh-keyed-endpoint-map ([363dece](https://github.com/ONREZA/nrz-cli/commit/363decea78e95d40c1b908f2e26e499039f43aa7))
- Merge pull request #34 from ONREZA/chore/refresh-cli-api ([d66ce38](https://github.com/ONREZA/nrz-cli/commit/d66ce384e57fdca05dffe034a013298f3e8cd5da))
- **deps:** refresh cli dependencies and api ([13491ee](https://github.com/ONREZA/nrz-cli/commit/13491ee81f155101938f1a1480a67d56de36377f))
- Merge pull request #28 from ONREZA/fix/dry-deploy-target ([4e3e447](https://github.com/ONREZA/nrz-cli/commit/4e3e447e9dc5598a1b4b527f5d154a3de9cbab69))
- Merge pull request #33 from ONREZA/fix/deploy-target-flags ([8288698](https://github.com/ONREZA/nrz-cli/commit/8288698f72a5f9f1d51c411628bb28881e843149))
- Merge pull request #30 from ONREZA/fix/db-wait-receipt ([7f6f79e](https://github.com/ONREZA/nrz-cli/commit/7f6f79eb4395315f6b5a984587f6877ca21b558f))
- Merge pull request #29 from ONREZA/docs/read-only-agent-preflight ([4731558](https://github.com/ONREZA/nrz-cli/commit/4731558ebb8181c28255f4125d1da1efc3e9cd54))
- Merge pull request #27 from ONREZA/fix/skip-prebuilt-adapter ([0669ed3](https://github.com/ONREZA/nrz-cli/commit/0669ed3a01699c60f87c6a18a0beccd751c15e57))

### 📚 Documentation

- **cli:** document native toolchain upgrade ([b6e290e](https://github.com/ONREZA/nrz-cli/commit/b6e290ef8c14847d9734c39027633568541d9b64))
- **cli:** use read-only agent preflight ([dde9b4f](https://github.com/ONREZA/nrz-cli/commit/dde9b4f9f3ce02b8ae83ee28b7c02041d42281ab))

### 🐛 Bug Fixes

- **deps:** pin iroh endpoint map backport ([7806b15](https://github.com/ONREZA/nrz-cli/commit/7806b15be0709a76d0d9aa8060568d042e6e8074))
- **deploy:** preserve target and live receipt ([a67a148](https://github.com/ONREZA/nrz-cli/commit/a67a148cdb80350a1f647c2a870e1bfcd5643b4c))
- **deploy:** reject conflicting target flags ([bd3d9fe](https://github.com/ONREZA/nrz-cli/commit/bd3d9fef38121ba752b519234d7f4bd568354660))
- **db:** report accepted receipt before wait ([f5414bc](https://github.com/ONREZA/nrz-cli/commit/f5414bc71f47c1eb2d601cfdc41781095fb2feb2))
- **deploy:** report resolved dry-run target ([9aefe4f](https://github.com/ONREZA/nrz-cli/commit/9aefe4f3eff36ca075d0e6de5acfb5e89ec7df8b))
- **deploy:** skip prebuilt adapter preparation ([e729fca](https://github.com/ONREZA/nrz-cli/commit/e729fca650ef335586f0fdfa57c1f744fa001a5b))

### ✅ Testing

- **build:** qualify pinned compilers ([099e9ad](https://github.com/ONREZA/nrz-cli/commit/099e9ad83ab2002f6de1fbe9959c6b1852f7b8ad))
- **db:** parse framed receipt output ([62b1880](https://github.com/ONREZA/nrz-cli/commit/62b188003fabd46d9c368149a8d5d0cca1501a05))

## [0.54.1] - 2026-11-30

### 🐛 Bug Fixes

- **deploy:** close unopened source uploads ([d605346](https://github.com/ONREZA/nrz-cli/commit/d6053460637545c1505248a46458b5636e5c35d5))

### 🔧 Changed

- **ci:** harden workflows and add security scans ([9883667](https://github.com/ONREZA/nrz-cli/commit/9883667bb76eb52ee83a58932b86807c42e1bf36))

### ✨ Features

- **db:** support durable Kaiki database operations ([740f979](https://github.com/ONREZA/nrz-cli/commit/740f9798bc4a7753a82e1fadc8e9f5996f32ea87))

## [0.54.0] - 2026-11-21

### ✨ Features

- **deploy:** speed up source publication ([bc3a1f2](https://github.com/ONREZA/nrz-cli/commit/bc3a1f2960b87ed5316e7edc81cef5d83b9eae49))

## [0.53.0] - 2026-11-21

### ✨ Features

- **deploy:** report source stage timings ([acf5af8](https://github.com/ONREZA/nrz-cli/commit/acf5af8b31a52befef86f14f6b28392c862c895f))

## [0.52.2] - 2026-11-21

### 🔧 Changed

- **deps:** pin updated functions runtime ([b894364](https://github.com/ONREZA/nrz-cli/commit/b89436408396163a7273ff63ff98e785ce6b82aa))

## [0.52.1] - 2026-11-21

### 🔧 Changed

- **deps:** refresh cli dependencies ([07abd79](https://github.com/ONREZA/nrz-cli/commit/07abd79c750476e66176af620be4cd6213cc6c28))

## [0.52.0] - 2026-11-20

### 🐛 Bug Fixes

- **cli:** scope env commands to a service ([99ab19e](https://github.com/ONREZA/nrz-cli/commit/99ab19e9aa4a6e39532f892a217d42f7cec01ae4))

## [0.51.2] - 2026-11-20

### 🐛 Bug Fixes

- **cli:** preserve cleanup evidence unions ([280b79f](https://github.com/ONREZA/nrz-cli/commit/280b79f01a25bae75146cb7df7bc097ef225855b))

## [0.51.1] - 2026-11-20

### 🐛 Bug Fixes

- **cli:** include fork service urls ([745d537](https://github.com/ONREZA/nrz-cli/commit/745d537ddc60fb9a5dfcd493c198565b9b19386d))

## [0.51.0] - 2026-11-20

### ✨ Features

- **cli:** add product forks and publication ([28be89d](https://github.com/ONREZA/nrz-cli/commit/28be89dda3abac6eb2c95b40b9a2d1b4720b7f55))

## [0.50.4] - 2026-11-19

### 🐛 Bug Fixes

- **cli:** preserve service source defaults ([de629be](https://github.com/ONREZA/nrz-cli/commit/de629be670de8c58987f0852bdee52343ab67edd))

## [0.50.3] - 2026-11-13

### 🐛 Bug Fixes

- **build:** preserve next image source routes ([e6d4692](https://github.com/ONREZA/nrz-cli/commit/e6d46926feadf89b3f9ec8eed64d5e8d1464847c))
- **build:** preserve hoisted workspace links ([7ebbbb5](https://github.com/ONREZA/nrz-cli/commit/7ebbbb5c7b712339c17b177d38ac88ecf0b906ec))

## [0.50.2] - 2026-11-08

### 🐛 Bug Fixes

- **build:** preserve tools and native errors ([1392082](https://github.com/ONREZA/nrz-cli/commit/13920824e50fbe2edb624c4b9c952b9d44a90e57))

## [0.50.1] - 2026-11-06

### 🐛 Bug Fixes

- **build:** preserve admitted python compiler ([f5da5a9](https://github.com/ONREZA/nrz-cli/commit/f5da5a92fab6654222682995a34642bd2f956187))

## [0.50.0] - 2026-11-06

### 🔧 Changed

- **emulator:** pin functions bun 1.4.4 ([17926d5](https://github.com/ONREZA/nrz-cli/commit/17926d558eaebe616e6625001aaae1ba2e714b57))
- **deps:** sync runtime toolchain pins ([458ee3c](https://github.com/ONREZA/nrz-cli/commit/458ee3c1f3231b78bc3a255f52e4e4c7dd119c2a))
- **deps:** refresh source publisher pins ([8fef5fa](https://github.com/ONREZA/nrz-cli/commit/8fef5faf54ce0adf1bc7516fb33fcadc34a16623))

### ✨ Features

- **kv:** add platform kv v2 commands ([24b544f](https://github.com/ONREZA/nrz-cli/commit/24b544ff15e3398db7e0b107181083e911b8352c))

### 🐛 Bug Fixes

- **deploy:** package standalone tanstack output ([330575c](https://github.com/ONREZA/nrz-cli/commit/330575ce71c6d8ec189ea2f6ed4b93998f3050f7))
- **deploy:** preserve local build provenance ([4d1a8de](https://github.com/ONREZA/nrz-cli/commit/4d1a8dedd27cb5ac6834d7d59894c7918f8ef5ca))
- **build:** accept inert arm prebuilds ([eddde8f](https://github.com/ONREZA/nrz-cli/commit/eddde8f1af2cc2181a3d8b4649409b2c7976b18b))
- **build:** bound native artifact reads ([6690af4](https://github.com/ONREZA/nrz-cli/commit/6690af46079a5e127d0494ccd5dcb405cf4d5a75))
- **deploy:** publish ia32 addon support ([1bd94f7](https://github.com/ONREZA/nrz-cli/commit/1bd94f7c0286d4345eb7031dff6b5c2b1a826943))
- **deploy:** allow win32 ia32 addon variants ([aee5a30](https://github.com/ONREZA/nrz-cli/commit/aee5a30d7c360439c768a50c52c1e37b4c628170))

## [0.49.8] - 2026-10-30

### 🐛 Bug Fixes

- **deploy:** retain implicit runtime artifacts ([459033f](https://github.com/ONREZA/nrz-cli/commit/459033f9e84c2cb5b57dc879a4e913c4308cb0e6))

## [0.49.7] - 2026-10-29

### 🐛 Bug Fixes

- **build:** retain authored output authority ([c2d1171](https://github.com/ONREZA/nrz-cli/commit/c2d1171606580bc3d0414490ddc582d2bfada7e3))

## [0.49.6] - 2026-10-29

### 🐛 Bug Fixes

- **deploy:** resume stalled source transfers ([15b1d82](https://github.com/ONREZA/nrz-cli/commit/15b1d82f78b681eb34accbf42d6714346af9557d))
- **deploy:** preserve ssr runtime handoff ([3c124be](https://github.com/ONREZA/nrz-cli/commit/3c124bef6f0bf7a20a7167e97f21ae429469f41a))

## [0.49.5] - 2026-10-29

### 🐛 Bug Fixes

- **deploy:** bind output without serving intent ([f3acc46](https://github.com/ONREZA/nrz-cli/commit/f3acc4606892260deeec2d8948c5e3ff954831a6))

## [0.49.4] - 2026-10-29

### 🐛 Bug Fixes

- **deploy:** normalize next static urls ([84e27b4](https://github.com/ONREZA/nrz-cli/commit/84e27b4cbbd9ac76b3a873fd90d8cd435ef0ff30))
- **deploy:** match generic runtime targets ([b9ff75b](https://github.com/ONREZA/nrz-cli/commit/b9ff75b64b180da4c7d66e12726c6a4bf14bc9c3))

## [0.49.3] - 2026-10-29

### ⚡ Performance

- **cli:** avoid redundant source hashing ([e2b3eec](https://github.com/ONREZA/nrz-cli/commit/e2b3eecaf83c7caee63c9ad4901be142b280f1d8))

## [0.49.2] - 2026-10-28

### 📚 Documentation

- **release:** reset unpublished changelog ([6725453](https://github.com/ONREZA/nrz-cli/commit/6725453707a88760c4284a3eb12ff1950dc39eed))

### 🐛 Bug Fixes

- **deploy:** probe available python directly ([41c31a9](https://github.com/ONREZA/nrz-cli/commit/41c31a91a607849f52b8c8324953ddebcc162ff7))
- **deploy:** use available runtime compilers ([ebe25e3](https://github.com/ONREZA/nrz-cli/commit/ebe25e3683a034dde26483e3b5868ef5662e7c87))
- **deploy:** preserve dependency ownership ([cc727f7](https://github.com/ONREZA/nrz-cli/commit/cc727f7b1114851dfcbc0f31e5d9e1e19a5bee21))
- **deploy:** preserve runtime declarations ([f7673e0](https://github.com/ONREZA/nrz-cli/commit/f7673e09de8ab66549306a802e6a944f7bfe797d))

### ✅ Testing

- **deploy:** align compiler probe contracts ([4a2536a](https://github.com/ONREZA/nrz-cli/commit/4a2536aab7c424d062324efe117e8bd61807cc74))

### ✨ Features

- **cli:** advertise raw runtime declarations ([e2ffeca](https://github.com/ONREZA/nrz-cli/commit/e2ffeca9e01dcfd1881201d08d66f2aa27d01c60))

### ⚡ Performance

- **deploy:** skip producer file syncs ([bd3f445](https://github.com/ONREZA/nrz-cli/commit/bd3f44597894cc023536516c8f322472967df71f))

## [0.49.1] - 2026-10-27

### 🐛 Bug Fixes

- **deploy:** retain source during reconciliation ([4ce3ce0](https://github.com/ONREZA/nrz-cli/commit/4ce3ce0be4db9cdd6f9ff392cb044a53d91a0e49))
- **deploy:** admit bun build provenance ([4281327](https://github.com/ONREZA/nrz-cli/commit/4281327d5ccd019a647c9caf677235d093ab136d))
- **deploy:** expose manifest pool capacity ([8356319](https://github.com/ONREZA/nrz-cli/commit/8356319e9aa8404edc1a178594e8587b22de5e67))
- **deploy:** validate foreign addon aliases ([f21663c](https://github.com/ONREZA/nrz-cli/commit/f21663cc952a0f2e1ede2915884cc73d1b6abf30))

## [0.49.0] - 2026-10-26

### ✨ Features

- **deploy:** resume live source transfers ([c8257fe](https://github.com/ONREZA/nrz-cli/commit/c8257fed0620fd295a6e3436e7321314fd33c3af))

### ✅ Testing

- **tests:** qualify source transfers ([a2b06f4](https://github.com/ONREZA/nrz-cli/commit/a2b06f4fb2f3a25d422451b16333f228dc994a79))

## [0.48.6] - 2026-10-26

### 🐛 Bug Fixes

- **ci:** install rust before moon setup ([fbe21a0](https://github.com/ONREZA/nrz-cli/commit/fbe21a08d6d1575a11a8ff46265040302e7f8eaa))

### 🔧 Changed

- **deps:** refresh tools and dependencies ([9eed1df](https://github.com/ONREZA/nrz-cli/commit/9eed1df2b222d6ae9fab7ad0568961a70ac5113d))
- **deps:** refresh transport forks ([acbdf0d](https://github.com/ONREZA/nrz-cli/commit/acbdf0d4d58579a75c773bdcbfb98306abb7a63c))

## [0.48.5] - 2026-10-26

### 🐛 Bug Fixes

- **deploy:** pin immediate native batches ([3346882](https://github.com/ONREZA/nrz-cli/commit/334688290219f387e68ad99341a0fc854100f6e9))
- **deploy:** retain admitted transfer lifetime ([d072c8e](https://github.com/ONREZA/nrz-cli/commit/d072c8efbbee966be69f8277a23797778f97db90))

## [0.48.4] - 2026-10-24

### 🐛 Bug Fixes

- **build:** preserve next public fallback ([1ec9865](https://github.com/ONREZA/nrz-cli/commit/1ec986514d5e26f4234775eaa852c14a8b490264))
- **deploy:** size publication from source ([cb29ccc](https://github.com/ONREZA/nrz-cli/commit/cb29ccc51a0a6e253b9a73326238d3a1895bcc8f))

## [0.48.3] - 2026-10-23

### 🐛 Bug Fixes

- **cli:** normalize qualification export ([9aee28c](https://github.com/ONREZA/nrz-cli/commit/9aee28c1d0979ac3cb76ed1aa4195b435ceea790))

## [0.48.2] - 2026-10-23

### 🐛 Bug Fixes

- **deploy:** bound native verification memory ([e71f45b](https://github.com/ONREZA/nrz-cli/commit/e71f45be6660b9ef5768a2735bc161a489829e4e))

## [0.48.1] - 2026-10-23

### 🐛 Bug Fixes

- **release:** use repository rust toolchain ([fc59fd1](https://github.com/ONREZA/nrz-cli/commit/fc59fd133071022b3ad45ffdf9b2db43f26baa72))

## [0.48.0] - 2026-10-23

### ♻️ Changed

- **deploy:** remove v1 publication ([4efad6b](https://github.com/ONREZA/nrz-cli/commit/4efad6b1fd923ec2db7b745ee3d4e99ac291daca))
- **deploy:** reuse runtime layer predicate ([7c47010](https://github.com/ONREZA/nrz-cli/commit/7c47010cf1871ec1491222d23b220c64452bae37))

### 🐛 Bug Fixes

- **deploy:** preserve inferred bun launch ([d833036](https://github.com/ONREZA/nrz-cli/commit/d833036138b9b09168e1a8874f632f52019ca078))
- **deploy:** preserve preparation diagnostics ([9af7df3](https://github.com/ONREZA/nrz-cli/commit/9af7df3e459cb117bfdeb6a8ed5bc59508dc7fd1))
- **build:** integrate verifier memory admission ([fe8ebd2](https://github.com/ONREZA/nrz-cli/commit/fe8ebd26964fec7b267041da843fa9f5c6e23677))
- **deploy:** recover uploads after s3 conflict ([8d6d21d](https://github.com/ONREZA/nrz-cli/commit/8d6d21d4a6f6c81391f7b5c2818a8e9abe5502d8))
- **build:** admit source verifier memory ([4ea1625](https://github.com/ONREZA/nrz-cli/commit/4ea1625de5802600372711aefe6f09b7e8b55a68))

### ✨ Features

- **deploy:** default to source v2 ([ff3e664](https://github.com/ONREZA/nrz-cli/commit/ff3e66464ea95bbb065684765cd620fa1186d48f))
- **build:** publish bounded artifact sources ([fd47995](https://github.com/ONREZA/nrz-cli/commit/fd479951f4e429b9488b120c96126e756285e730))

### 🔧 Changed

- **deps:** update tools and dependencies ([0ad5c25](https://github.com/ONREZA/nrz-cli/commit/0ad5c2575fbabbb78b2eeeeafc9c86742b5772aa))

## [0.47.2] - 2026-10-19

### 🐛 Bug Fixes

- **deploy:** retry source upload conflicts ([5c531e5](https://github.com/ONREZA/nrz-cli/commit/5c531e5eaf1ee88b282aa908d7672ba90be71327))

## [0.47.1] - 2026-10-17

### 🐛 Bug Fixes

- **cli:** preserve remote detection semantics ([cda349b](https://github.com/ONREZA/nrz-cli/commit/cda349b05c9aec4f248791917bd50a96148e545f))
- **deploy:** report admission wait progress ([402e36b](https://github.com/ONREZA/nrz-cli/commit/402e36b589d2261620c919b59aaaf76e354550d2))

## [0.47.0] - 2026-10-14

### ✅ Testing

- **deploy:** reject unavailable services ([87317f9](https://github.com/ONREZA/nrz-cli/commit/87317f96a06d80bdf1aa7e61905c2f62284289c2))
- **deploy:** cover selected service workflows ([1bc4d29](https://github.com/ONREZA/nrz-cli/commit/1bc4d29195d7a019013b5ad8a6762791e0276682))

### 🐛 Bug Fixes

- **deploy:** isolate checkout git routing ([8fcd846](https://github.com/ONREZA/nrz-cli/commit/8fcd846aace207d5833820dd29aeb9a89e6ad2af))
- **deploy:** preserve admitted set workflows ([953ee66](https://github.com/ONREZA/nrz-cli/commit/953ee6613f02cc79beee2b596c3abd8448aeab64))

### ✨ Features

- **cli:** deploy selected service sets ([61573ba](https://github.com/ONREZA/nrz-cli/commit/61573ba5fdf8481d79edadd4d2ce853c0d102c91))

## [0.46.0] - 2026-10-13

### 🐛 Bug Fixes

- **release:** accept the selected lock version ([74d67b1](https://github.com/ONREZA/nrz-cli/commit/74d67b1cad316307fbdd56ce0f24bdcb855fc572))

### ✨ Features

- **release:** hold verified draft assets ([07fcbe6](https://github.com/ONREZA/nrz-cli/commit/07fcbe681000fdd09a3b8fa055d0fb549710ef22))
- **cli:** add private endpoint declarations ([a2918ce](https://github.com/ONREZA/nrz-cli/commit/a2918cee1c35277d6c6ba1fad8af83c98dba8ec0))
- **cli:** show project environments ([9d527f2](https://github.com/ONREZA/nrz-cli/commit/9d527f25aec933feb397a56becddbe2bf3500a45))

## [0.45.1] - 2026-10-12

### 🐛 Bug Fixes

- **tests:** match admitted bun to local tool ([ca50267](https://github.com/ONREZA/nrz-cli/commit/ca502676ba76504c270ee046cd04223f7409e294))
- **deploy:** retain runtime policy owner ([54d32c4](https://github.com/ONREZA/nrz-cli/commit/54d32c46548635e5a9f9042e2ef92e4981a25870))

## [0.45.0] - 2026-10-12

### 🐛 Bug Fixes

- **deploy:** honor runtime policy and provenance ([17e843d](https://github.com/ONREZA/nrz-cli/commit/17e843da549b532d34d6de95f7ced21b4ca3017e))
- **cli:** preserve nullable deployment history ([1f7b550](https://github.com/ONREZA/nrz-cli/commit/1f7b5508f5e9d7382e237441dcf4bf3fba5eef2b))
- **cli:** preserve scalar union wire values ([95ebeb5](https://github.com/ONREZA/nrz-cli/commit/95ebeb55542dbe1b178ae6ef7189ad604cf159ed))
- **deploy:** sync runtime bun projection ([3c72905](https://github.com/ONREZA/nrz-cli/commit/3c72905a242290aafad66c6dc8feca1820994cb0))

### ✨ Features

- **cli:** support product service contexts ([3ee9919](https://github.com/ONREZA/nrz-cli/commit/3ee991940ac7a13b113ba95e38534172d522c054))

## [0.44.0] - 2026-10-10

### ✨ Features

- **deploy:** opt in to early observation finish ([b02ebd5](https://github.com/ONREZA/nrz-cli/commit/b02ebd5d6c0383fac6cf01e2cde82c31449ab994))

## [0.43.2] - 2026-10-09

### 🐛 Bug Fixes

- **release:** resolve node script imports ([b45f56b](https://github.com/ONREZA/nrz-cli/commit/b45f56b5ce20c814e73f2bc9f901d0526890a896))
- **release:** isolate git subprocess routing ([590475a](https://github.com/ONREZA/nrz-cli/commit/590475a7a7b6e2f746b6f1d5b55527f0c3daeadc))
- **deploy:** align build and preview flows ([f586cac](https://github.com/ONREZA/nrz-cli/commit/f586cac0f08604656ce2e14130608c6a47fd7600))

## [0.43.1] - 2026-10-09

### 🐛 Bug Fixes

- **release:** restore static linux builds ([784782b](https://github.com/ONREZA/nrz-cli/commit/784782ba17fc0f88098230e3dd79395ffa135e04))

## [0.43.0] - 2026-10-09

### ♻️ Changed

- **deploy:** harden source bundle custody ([1080af9](https://github.com/ONREZA/nrz-cli/commit/1080af9d759dda0054d936afe42204889b9f9483))
- **cli:** reduce mutation and clone debt ([ee1ff6d](https://github.com/ONREZA/nrz-cli/commit/ee1ff6dba339c1ddd13ec597f40d396e7304a261))
- **cli:** consolidate detection and debt ([c924f65](https://github.com/ONREZA/nrz-cli/commit/c924f655442e53123e286ca6bce8eade27a4189d))

### 🐛 Bug Fixes

- **cli:** align detection paths and reduce debt ([934f7c2](https://github.com/ONREZA/nrz-cli/commit/934f7c2519622930fbee25a6632b43fe4e2e29b1))

### 🔧 Changed

- add codegraph & update deps ([d532237](https://github.com/ONREZA/nrz-cli/commit/d5322372d3f94d3cc47cae76f64094c058c59da0))
- **ci:** migrate tooling to moon and proto ([a0d9089](https://github.com/ONREZA/nrz-cli/commit/a0d90890d924df2dfc7ea4d639bbf373e1d7a305))

### ✨ Features

- **deploy:** add qualified language support ([4022122](https://github.com/ONREZA/nrz-cli/commit/4022122025bad6ca5bca1d991d296b24e3d8de34))

## [0.42.6] - 2026-10-06

### 🐛 Bug Fixes

- **ci:** install npm for build integration ([1bb97a6](https://github.com/ONREZA/nrz-cli/commit/1bb97a6ea79b59cf07ed850ff49a3d070b2872fd))
- **deploy:** refresh post-build runtime detection ([e05ccf2](https://github.com/ONREZA/nrz-cli/commit/e05ccf2ba01706b442bbad1aed0d2ba1f4ddc5fb))
- **release:** allow npm channel recovery ([9359de9](https://github.com/ONREZA/nrz-cli/commit/9359de9c838ae11bb42bb8dff7d99da9e1d8a507))

## [0.42.5] - 2026-10-05

### 🐛 Bug Fixes

- **deploy:** freeze source runtime declarations ([517ef7c](https://github.com/ONREZA/nrz-cli/commit/517ef7cd5fa1dd08ce2e13c55ea607da3d42f981))
- **deploy:** share source runtime validation ([13baa46](https://github.com/ONREZA/nrz-cli/commit/13baa4667da24d8654523e1ab9ae1f50c58e2e79))

## [0.42.4] - 2026-10-05

### 🐛 Bug Fixes

- **deploy:** preserve application runtime intent ([519254e](https://github.com/ONREZA/nrz-cli/commit/519254e42157767fcd585fae9e91ed09286dd2ba))
- **deploy:** sync compute config response ([781aecd](https://github.com/ONREZA/nrz-cli/commit/781aecd73b21b7d58422ec22adcd5900423753c9))

## [0.42.3] - 2026-10-04

### 🐛 Bug Fixes

- **build:** validate node publication contracts ([2d8120a](https://github.com/ONREZA/nrz-cli/commit/2d8120a7dd9ec9341f4ab7872c0feb93c984f03d))
- **deploy:** preserve node launch targets ([c41e55c](https://github.com/ONREZA/nrz-cli/commit/c41e55cfc18436286f2fe6e803490d6a12128c75))

## [0.42.2] - 2026-10-04

### 🐛 Bug Fixes

- **deploy:** enforce source bundle admission caps (#15) ([a3a9a22](https://github.com/ONREZA/nrz-cli/commit/a3a9a221f8375a69ecb394eec13a2e3d7ffb9433))

## [0.42.1] - 2026-10-03

### 🐛 Bug Fixes

- **deploy:** allow queued activation wait ([6fe8673](https://github.com/ONREZA/nrz-cli/commit/6fe86732c6d3177489efa91cfaa865e8da93147d))

## [0.42.0] - 2026-10-01

### 🔧 Changed

- **deps:** update deps ([ac64976](https://github.com/ONREZA/nrz-cli/commit/ac649766d096b1d0d418c9cfb7ef820af189be6f))

### ♻️ Changed

- **build:** share contract codegen ([9e63388](https://github.com/ONREZA/nrz-cli/commit/9e633883c235de0f8b0172a91bacccb56b69490c))

### ✨ Features

- **cli:** use environment release contracts ([57c342d](https://github.com/ONREZA/nrz-cli/commit/57c342d308a33bbd81f2665f811b46657985ea14))

### 🐛 Bug Fixes

- **ci:** provide bun for runtime tests ([de0b8fc](https://github.com/ONREZA/nrz-cli/commit/de0b8fc136e93f574c5939c79ca026bee597a959))

## [0.41.3] - 2026-09-25

### 🐛 Bug Fixes

- **deploy:** validate edge handoff graph ([d50efb0](https://github.com/ONREZA/nrz-cli/commit/d50efb01abcec385d4b2fca88c29ced07b74d53b))
- **build:** align artifact schemas with valibot ([0fdb5ab](https://github.com/ONREZA/nrz-cli/commit/0fdb5ab340e0cf6793802035982b5ca66c0e07a0))
- **cli:** staging policy ([929e70a](https://github.com/ONREZA/nrz-cli/commit/929e70acbd05b86ea88ee2df515548245a486627))

## [0.41.2] - 2026-09-20

### 🔧 Changed

- **deps:** update deps and dagger to v0.21.9 ([7206904](https://github.com/ONREZA/nrz-cli/commit/72069046cfdd45a87d48f780fcb62b90bcc4646c))

## [0.41.1] - 2026-09-20

### 🔧 Changed

- **deps:** update deps ([9458e59](https://github.com/ONREZA/nrz-cli/commit/9458e595f85e08ca6c3824cd9c8b9bb22c499861))

### 🐛 Bug Fixes

- **deploy:** package bun runtime dependencies ([5449b53](https://github.com/ONREZA/nrz-cli/commit/5449b53e85dde9db817e309745948ecbad9e7cb3))
- **ci:** install git for metadata checks ([2d6a0a6](https://github.com/ONREZA/nrz-cli/commit/2d6a0a69f742148d67f3c5f4d393112655b6ff1d))

## [0.41.0] - 2026-09-12

### ✨ Features

- **cli:** adopt public runtime and API SDK ([f7e656a](https://github.com/ONREZA/nrz-cli/commit/f7e656ac2acf8255e1e729ebf443b5f3885613b9))

## [0.40.3] - 2026-09-12

### 🐛 Bug Fixes

- **deploy:** sync shared dependency bindings ([f4a8276](https://github.com/ONREZA/nrz-cli/commit/f4a82769928e0666e2a0f5caf4c6c8443bc21dd2))

## [0.40.2] - 2026-09-11

### 🐛 Bug Fixes

- **build:** prune incompatible native dependencies ([9673edd](https://github.com/ONREZA/nrz-cli/commit/9673eddf9991ee89ed8a95fcdeb1a8324d8f7fd2))
- **deploy:** bound activation wait safely ([ce676f4](https://github.com/ONREZA/nrz-cli/commit/ce676f46aa24d0b41ca670ebd85f76b5a8dfee17))

## [0.40.1] - 2026-09-09

### 🐛 Bug Fixes

- **deploy:** honor process manifest intent ([27695fa](https://github.com/ONREZA/nrz-cli/commit/27695faaa0d49f1d8436edad6ff4535b415c2576))

## [0.40.0] - 2026-09-06

### ✨ Features

- **build:** publish compute launch profiles ([d709194](https://github.com/ONREZA/nrz-cli/commit/d709194817d5c55d89d71442a7db9f99bf8b982b))

## [0.39.3] - 2026-09-05

### 🐛 Bug Fixes

- **build:** trace executable next closure ([ad11954](https://github.com/ONREZA/nrz-cli/commit/ad119549734cdde8ab6b237da7f6bf0e6463817d))

### 🔧 Changed

- **deps:** update deps ([61a930f](https://github.com/ONREZA/nrz-cli/commit/61a930f25c3a07860ecf783d23fbf50130e02bbc))

## [0.39.2] - 2026-09-05

### 🐛 Bug Fixes

- **deploy:** materialize python dependencies ([e2e1299](https://github.com/ONREZA/nrz-cli/commit/e2e1299c7a6f9e7e909150c5724718009dacf17a))

## [0.39.1] - 2026-09-04

### 🐛 Bug Fixes

- **deploy:** restore Next 16 traces ([9e5235a](https://github.com/ONREZA/nrz-cli/commit/9e5235a2951ead4bc14dddb1ace7d4e6cc236fde))

## [0.39.0] - 2026-09-04

### 🐛 Bug Fixes

- **deploy:** harden edge runner contract ([a76c7ee](https://github.com/ONREZA/nrz-cli/commit/a76c7ee2aa76d2227bb4e6d5ed447b2c24d497de))

### ✨ Features

- **deploy:** qualify Python runtime ([596d8e9](https://github.com/ONREZA/nrz-cli/commit/596d8e92337bc83faf0efc539bb84c04850cb1fa))

## [0.39.0-beta.6] - 2026-09-04

### 🐛 Bug Fixes

- **deploy:** fence platform resume inputs ([c32d777](https://github.com/ONREZA/nrz-cli/commit/c32d777bb352bb403b736b7e0ad1123c430a639d))
- **deploy:** harden edge runner contract ([8d44d7a](https://github.com/ONREZA/nrz-cli/commit/8d44d7ae0af15d9b9c1863572ff196b6294e7a2c))

### ✨ Features

- **deploy:** qualify Python runtime ([596d8e9](https://github.com/ONREZA/nrz-cli/commit/596d8e92337bc83faf0efc539bb84c04850cb1fa))

## [0.39.0-beta.5] - 2026-09-04

### 🐛 Bug Fixes

- **deploy:** harden edge runner contract ([8d44d7a](https://github.com/ONREZA/nrz-cli/commit/8d44d7ae0af15d9b9c1863572ff196b6294e7a2c))

### ✨ Features

- **deploy:** qualify Python runtime ([596d8e9](https://github.com/ONREZA/nrz-cli/commit/596d8e92337bc83faf0efc539bb84c04850cb1fa))

## [0.39.0-beta.4] - 2026-09-03

### ✨ Features

- **deploy:** preserve Python build contract ([6b3efc8](https://github.com/ONREZA/nrz-cli/commit/6b3efc810ae96931ca1f28d0ae626607ebd39452))
- **deploy:** add managed Python toolchain ([a33d537](https://github.com/ONREZA/nrz-cli/commit/a33d537d36b607c4e390ca29c3636d2b683e36fe))
- **deploy:** add Python runtime support ([c4f8919](https://github.com/ONREZA/nrz-cli/commit/c4f8919a4db03697ce3e5efa6cbe8d30e5e346c4))

### 🐛 Bug Fixes

- **cli:** align deployment API contracts ([3446d83](https://github.com/ONREZA/nrz-cli/commit/3446d83e5f4e9cbddb90264ab9fcf9181e67775d))
- **deps:** sync platform runtime crates ([b80bb2a](https://github.com/ONREZA/nrz-cli/commit/b80bb2a8593b720a21bf94c6ea039ea37af6230c))
- **build:** sync dependency artifact contract ([fc79b8c](https://github.com/ONREZA/nrz-cli/commit/fc79b8ca2650e454bd53ae4e6353bd9a7dcc518d))

## [0.39.0-beta.3] - 2026-09-03

### 🐛 Bug Fixes

- **cli:** align deployment API contracts ([3446d83](https://github.com/ONREZA/nrz-cli/commit/3446d83e5f4e9cbddb90264ab9fcf9181e67775d))
- **deps:** sync platform runtime crates ([b80bb2a](https://github.com/ONREZA/nrz-cli/commit/b80bb2a8593b720a21bf94c6ea039ea37af6230c))
- **build:** sync dependency artifact contract ([fc79b8c](https://github.com/ONREZA/nrz-cli/commit/fc79b8ca2650e454bd53ae4e6353bd9a7dcc518d))

### ✨ Features

- **deploy:** add managed Python toolchain ([a33d537](https://github.com/ONREZA/nrz-cli/commit/a33d537d36b607c4e390ca29c3636d2b683e36fe))
- **deploy:** add Python runtime support ([c4f8919](https://github.com/ONREZA/nrz-cli/commit/c4f8919a4db03697ce3e5efa6cbe8d30e5e346c4))

## [0.39.0-beta.2] - 2026-09-03

### ✨ Features

- **deploy:** add managed Python toolchain ([a33d537](https://github.com/ONREZA/nrz-cli/commit/a33d537d36b607c4e390ca29c3636d2b683e36fe))
- **deploy:** add Python runtime support ([c4f8919](https://github.com/ONREZA/nrz-cli/commit/c4f8919a4db03697ce3e5efa6cbe8d30e5e346c4))

### 🐛 Bug Fixes

- **deps:** sync platform runtime crates ([b80bb2a](https://github.com/ONREZA/nrz-cli/commit/b80bb2a8593b720a21bf94c6ea039ea37af6230c))
- **build:** sync dependency artifact contract ([fc79b8c](https://github.com/ONREZA/nrz-cli/commit/fc79b8ca2650e454bd53ae4e6353bd9a7dcc518d))

## [0.39.0-beta.1] - 2026-09-03

### 🐛 Bug Fixes

- **deps:** sync platform runtime crates ([b80bb2a](https://github.com/ONREZA/nrz-cli/commit/b80bb2a8593b720a21bf94c6ea039ea37af6230c))
- **build:** sync dependency artifact contract ([fc79b8c](https://github.com/ONREZA/nrz-cli/commit/fc79b8ca2650e454bd53ae4e6353bd9a7dcc518d))

### ✨ Features

- **deploy:** add Python runtime support ([c4f8919](https://github.com/ONREZA/nrz-cli/commit/c4f8919a4db03697ce3e5efa6cbe8d30e5e346c4))

## [0.39.0-beta.0] - 2026-09-03

### ✨ Features

- **deploy:** add Python runtime support ([c4f8919](https://github.com/ONREZA/nrz-cli/commit/c4f8919a4db03697ce3e5efa6cbe8d30e5e346c4))

### 🐛 Bug Fixes

- **build:** sync dependency artifact contract ([fc79b8c](https://github.com/ONREZA/nrz-cli/commit/fc79b8ca2650e454bd53ae4e6353bd9a7dcc518d))

## [0.38.2] - 2026-09-02

### 🐛 Bug Fixes

- **cli:** restore windows publication build ([ced1b97](https://github.com/ONREZA/nrz-cli/commit/ced1b97bd357e7502e2bc9c2a9432e051e911cec))

## [0.38.1] - 2026-09-02

### 🐛 Bug Fixes

- **cli:** restore windows release build ([249792e](https://github.com/ONREZA/nrz-cli/commit/249792e14415c305bb5694e3a4ee1ab92da3b488))

## [0.38.0] - 2026-09-02

### ✨ Features

- **deploy:** unify runtime publication ([5b27b1d](https://github.com/ONREZA/nrz-cli/commit/5b27b1de4ffa83681d2024fc9577b2205fe8520e))
- **deploy:** add edge build handoff ([00324e4](https://github.com/ONREZA/nrz-cli/commit/00324e4943bc7bcf9156747fd2c39b8aec072465))

### 🔧 Changed

- **deps:** sync platform contracts ([450b4a1](https://github.com/ONREZA/nrz-cli/commit/450b4a1513901678f09cc04d7c0e6c7adb096d1b))

## [0.38.0-beta.3] - 2026-08-31

### ✅ Testing

- **deploy:** align runner context fixture ([666c9f7](https://github.com/ONREZA/nrz-cli/commit/666c9f74e25fe33d3277317da81aad117cb81755))

### 🐛 Bug Fixes

- **deploy:** restore build pipeline contracts ([fbd943b](https://github.com/ONREZA/nrz-cli/commit/fbd943b2e73a6fc716cd5602aadaaff847c4151a))
- **deploy:** run dependency lifecycle scripts ([965bbc0](https://github.com/ONREZA/nrz-cli/commit/965bbc04c2043f961f44af6fad9289691b21b5fc))

### ✨ Features

- **deploy:** add edge build handoff ([00324e4](https://github.com/ONREZA/nrz-cli/commit/00324e4943bc7bcf9156747fd2c39b8aec072465))

### 🔧 Changed

- **deps:** sync platform contracts ([450b4a1](https://github.com/ONREZA/nrz-cli/commit/450b4a1513901678f09cc04d7c0e6c7adb096d1b))

## [0.38.0-beta.2] - 2026-08-31

### ✅ Testing

- **cli:** reserve emulator port ([048dcc2](https://github.com/ONREZA/nrz-cli/commit/048dcc2f68f82f7223754b810fc1763c37791ea8))

### 🔧 Changed

- **deps:** merge current main ([1ba0979](https://github.com/ONREZA/nrz-cli/commit/1ba0979af6ae0f8ca0a5742e91ab30787ec3e035))
- **deps:** sync platform contracts ([450b4a1](https://github.com/ONREZA/nrz-cli/commit/450b4a1513901678f09cc04d7c0e6c7adb096d1b))

### ✨ Features

- **build:** add runtime artifact contract ([56394ac](https://github.com/ONREZA/nrz-cli/commit/56394acd12f84eeb4a7f6ecc846b266e0072f264))

## [0.38.0-beta.1] - 2026-08-29

### 🐛 Bug Fixes

- **deploy:** keep handoff portable ([cf17cfa](https://github.com/ONREZA/nrz-cli/commit/cf17cfa87b0fcbf36045ca7243079d9788516503))
- **deploy:** classify function config errors ([70adf22](https://github.com/ONREZA/nrz-cli/commit/70adf22021d4d1c6e262dfcd7bc93f9f3938d7bd))

### ✨ Features

- **deploy:** publish local build handoff ([c31eccc](https://github.com/ONREZA/nrz-cli/commit/c31eccc4d562b5e2d611adda548979eeb687f287))
- **build:** sync runtime artifact contract ([5b10e12](https://github.com/ONREZA/nrz-cli/commit/5b10e12de9a4c08521117ea7fa52edb68b708b05))

### 🔧 Changed

- **config:** sync platform terminology ([13d8511](https://github.com/ONREZA/nrz-cli/commit/13d851151644b0d70af24e1aeb9510d6358d3214))
- update vendored sync command ([a7329c6](https://github.com/ONREZA/nrz-cli/commit/a7329c6e5ec5c94b406f3c164209daf50b676249))
- **deps:** sync function source contract ([d032d05](https://github.com/ONREZA/nrz-cli/commit/d032d052f833620daac8f372f1402da3524bf275))

## [0.38.0-beta.0] - 2026-08-29

### ✨ Features

- **deploy:** publish local build handoff ([c31eccc](https://github.com/ONREZA/nrz-cli/commit/c31eccc4d562b5e2d611adda548979eeb687f287))
- **build:** sync runtime artifact contract ([5b10e12](https://github.com/ONREZA/nrz-cli/commit/5b10e12de9a4c08521117ea7fa52edb68b708b05))

### 🐛 Bug Fixes

- **deploy:** classify function config errors ([70adf22](https://github.com/ONREZA/nrz-cli/commit/70adf22021d4d1c6e262dfcd7bc93f9f3938d7bd))

### 🔧 Changed

- **config:** sync platform terminology ([13d8511](https://github.com/ONREZA/nrz-cli/commit/13d851151644b0d70af24e1aeb9510d6358d3214))
- update vendored sync command ([a7329c6](https://github.com/ONREZA/nrz-cli/commit/a7329c6e5ec5c94b406f3c164209daf50b676249))
- **deps:** sync function source contract ([d032d05](https://github.com/ONREZA/nrz-cli/commit/d032d052f833620daac8f372f1402da3524bf275))

## [0.37.3] - 2026-08-30

### 🐛 Bug Fixes

- **cli:** align runtime release (#13) ([76c3038](https://github.com/ONREZA/nrz-cli/commit/76c3038597cd2e3c2c47830de0f170ea1bb7b9e8))

## [0.37.2] - 2026-08-30

### 🐛 Bug Fixes

- **deploy:** verify protected live urls (#11) ([4dd5f38](https://github.com/ONREZA/nrz-cli/commit/4dd5f382caee6895e4c0e8108add1bdcc64389d1))
- **deploy:** classify function config errors ([70adf22](https://github.com/ONREZA/nrz-cli/commit/70adf22021d4d1c6e262dfcd7bc93f9f3938d7bd))

### 🔧 Changed

- **config:** sync platform terminology ([13d8511](https://github.com/ONREZA/nrz-cli/commit/13d851151644b0d70af24e1aeb9510d6358d3214))
- update vendored sync command ([a7329c6](https://github.com/ONREZA/nrz-cli/commit/a7329c6e5ec5c94b406f3c164209daf50b676249))
- **deps:** sync function source contract ([d032d05](https://github.com/ONREZA/nrz-cli/commit/d032d052f833620daac8f372f1402da3524bf275))

## [0.37.1] - 2026-08-23

### ♻️ Changed

- **deploy:** use native function preflight ([50f3ecf](https://github.com/ONREZA/nrz-cli/commit/50f3ecf562c257d894efff9edc5a1c53cb6c4086))

## [0.37.0] - 2026-08-17

### ✨ Features

- **cli:** embed functions runtime flow ([026ba61](https://github.com/ONREZA/nrz-cli/commit/026ba61b4a89804b4cf4ab4bac2d931d15f84b8e))
- image optimizer policies ([fd52a5f](https://github.com/ONREZA/nrz-cli/commit/fd52a5f40509dccc1af94d47e683a34e1bf31311))

### 🐛 Bug Fixes

- **release:** verify exact release assets ([f06bdf1](https://github.com/ONREZA/nrz-cli/commit/f06bdf143fbdc96a9ac8d9f355e12fde3ea08f36))
- **cli:** detect erased global aliases ([8d6a2ec](https://github.com/ONREZA/nrz-cli/commit/8d6a2ecda75a56f4d10ce0b5477b918feb3c5284))
- **build:** restrict pnpm prisma package sources ([227779a](https://github.com/ONREZA/nrz-cli/commit/227779a5db8501bcbb26177cc30b5cee65084151))

### 🔧 Changed

- **deps:** refresh rust toolchain ([f6c7ced](https://github.com/ONREZA/nrz-cli/commit/f6c7ced787d566e9466de28201bd0cb7e3d73454))

## [0.36.3] - 2026-07-29

### 🐛 Bug Fixes

- **deploy:** clarify deployment failures ([3fda924](https://github.com/ONREZA/nrz-cli/commit/3fda92420e65293f94d64a3ae57deda32fd3aace))
- **release:** trust published checksums ([fb0d0a3](https://github.com/ONREZA/nrz-cli/commit/fb0d0a39bc7ede0293f368f4ac63856bdf7a2ec5))
- **cli:** isolate function policy aliases ([af84fc0](https://github.com/ONREZA/nrz-cli/commit/af84fc0f9d28ad01e9592e1be869da3653f6f187))
- **cli:** address security review comments ([aade544](https://github.com/ONREZA/nrz-cli/commit/aade5447d1c2a2386e57170ae9b6d31b39e42cb5))
- **cli:** close security review gaps ([9b32ecf](https://github.com/ONREZA/nrz-cli/commit/9b32ecf4fc2d9461ee81438aeb177c63e51a7fc3))
- **cli:** improve security remediation dx ([2cd46f6](https://github.com/ONREZA/nrz-cli/commit/2cd46f6ee6dea5c8eeb653ecf14d93a3cdc7bad1))
- **release:** stage npm binary replacement ([a146a7c](https://github.com/ONREZA/nrz-cli/commit/a146a7c70e07eedd7c36468bc0af2b09202dcfd5))
- **cli:** preserve rules during replacement ([8d1d35f](https://github.com/ONREZA/nrz-cli/commit/8d1d35f0d0b1dfdf68834bfe48d26abf5cfe77ac))
- **build:** allow workspace pnpm prisma ([e588108](https://github.com/ONREZA/nrz-cli/commit/e5881085232085f2ec3a3b6522407a9687a6c937))
- **cli:** harden security boundaries ([cb7ef30](https://github.com/ONREZA/nrz-cli/commit/cb7ef3064b8177ed01fdc14295cf40f042da5f29))

### 📚 Documentation

- **cli:** remove completed findings report ([b71a0f7](https://github.com/ONREZA/nrz-cli/commit/b71a0f7caca7cd8e49d68695b5c9c2478a4b7575))

## [0.36.2] - 2026-07-16

### 🐛 Bug Fixes

- **deploy:** preserve deployment correctness ([0e7ac20](https://github.com/ONREZA/nrz-cli/commit/0e7ac20996af9f2a5fe03fd64ef165b98f315953))

## [0.36.1] - 2026-07-15

### 🐛 Bug Fixes

- **cli:** align server api contracts ([4d095b7](https://github.com/ONREZA/nrz-cli/commit/4d095b7ec5894331f5debcb2ac60e0592d96e323))

## [0.36.0] - 2026-07-15

### ✨ Features

- **deploy:** unify remote build execution ([fb083db](https://github.com/ONREZA/nrz-cli/commit/fb083dbba1c8b78fe431ecd74026d88b84293572))

## [0.36.0-beta.2] - 2026-07-14

### ✨ Features

- **cli:** materialize execution context ([b5157dd](https://github.com/ONREZA/nrz-cli/commit/b5157dd8a1baa0012c3d3da403ad369292a97bb2))
- **deploy:** add build log upload ([bb4c61a](https://github.com/ONREZA/nrz-cli/commit/bb4c61aae510a50509048630ee7a37067ccc9772))

### 🐛 Bug Fixes

- **deploy:** clarify uploaded build logs ([0698b12](https://github.com/ONREZA/nrz-cli/commit/0698b1247e2dd1882889969f381033961ec49037))
- **deploy:** batch build log uploads ([5e33373](https://github.com/ONREZA/nrz-cli/commit/5e33373eae2afffaf54023dcc03b8ec2464c5c92))

### 📚 Documentation

- **cli:** add beta migration guide ([c8a5be4](https://github.com/ONREZA/nrz-cli/commit/c8a5be49fade255ec1413ba1343a09cebc2af6e7))

## [0.36.0-beta.1] - 2026-07-14

### 🐛 Bug Fixes

- **deploy:** batch build log uploads ([5e33373](https://github.com/ONREZA/nrz-cli/commit/5e33373eae2afffaf54023dcc03b8ec2464c5c92))

### ✨ Features

- **deploy:** add build log upload ([bb4c61a](https://github.com/ONREZA/nrz-cli/commit/bb4c61aae510a50509048630ee7a37067ccc9772))

## [0.36.0-beta.0] - 2026-07-13

### ✨ Features

- **deploy:** add build log upload ([bb4c61a](https://github.com/ONREZA/nrz-cli/commit/bb4c61aae510a50509048630ee7a37067ccc9772))

## [0.35.2] - 2026-07-12

### 🐛 Bug Fixes

- **deploy:** harden artifact upload paths ([7f57276](https://github.com/ONREZA/nrz-cli/commit/7f57276655c7836d1465903034bf2cd654ebb959))

## [0.35.1] - 2026-07-05

### 🐛 Bug Fixes

- **build:** preserve prerender route fallthrough conditions ([72ec1af](https://github.com/ONREZA/nrz-cli/commit/72ec1aff42ba2236e13dcb0aedc0e96bb845e4cc))

## [0.35.0] - 2026-07-02

### 🔧 Changed

- **deps:** update deps ([9d4db2a](https://github.com/ONREZA/nrz-cli/commit/9d4db2ad6f042ef4b57bac61e3ab9659577e7841))

### 🐛 Bug Fixes

- **deploy:** recover source upload conflicts ([7e91ee3](https://github.com/ONREZA/nrz-cli/commit/7e91ee3aa2611216012646716c0ebcccc16da0d5))
- **build:** harden static HTML detection ([e1336fb](https://github.com/ONREZA/nrz-cli/commit/e1336fbdc478eb9b42665e50345996c71ad082d5))

### ♻️ Changed

- **deploy:** introduce declarative deploy planning ([5bc5948](https://github.com/ONREZA/nrz-cli/commit/5bc594849382b91ffc128f5bc2939ebbab41023c))

### ✨ Features

- **deploy:** add nextjs adapter support ([60a6f5e](https://github.com/ONREZA/nrz-cli/commit/60a6f5ef86a3f355e46d63f6a0edbc0bb05c5d6a))

## [0.35.0-beta.0] - 2026-06-24

### ✨ Features

- **deploy:** add nextjs adapter support ([60a6f5e](https://github.com/ONREZA/nrz-cli/commit/60a6f5ef86a3f355e46d63f6a0edbc0bb05c5d6a))

## [0.34.1] - 2026-06-21

### 🔧 Changed

- **ci:** sync dx tooling ([1dd332b](https://github.com/ONREZA/nrz-cli/commit/1dd332b684b2b9329be0690498532aa031d58d30))
- sync onreza contract vendor ([b9f391b](https://github.com/ONREZA/nrz-cli/commit/b9f391b503ac7a560bb0494550a3cee60697e20d))

### 🐛 Bug Fixes

- **cli:** sync server endpoint contracts ([d3f8c1a](https://github.com/ONREZA/nrz-cli/commit/d3f8c1ae079c2a1b355cd8d1b3c35def9e30410e))

## [0.34.0] - 2026-06-14

### 🐛 Bug Fixes

- **deploy:** reap build process group and harden structured log framing ([91d5b93](https://github.com/ONREZA/nrz-cli/commit/91d5b93beb14f226f1ece6029db8ff53eea80444))
- **release:** keep vendored crate versions stable ([fc99d52](https://github.com/ONREZA/nrz-cli/commit/fc99d52fdc05d89acf6272157aae1feaf704fd97))

### ✨ Features

- **cli:** validate edge rule path captures in rules check ([46537f5](https://github.com/ONREZA/nrz-cli/commit/46537f5b2cad585458187626740fe69b87ab8399))

## [0.33.0] - 2026-06-11

### ✨ Features

- **cli:** add functions invoke and rules workflow ([d1c38e7](https://github.com/ONREZA/nrz-cli/commit/d1c38e74bcfea34169337b36ec6ef3861dcae770))
- **cli:** simplify command scope and local db execution ([3200058](https://github.com/ONREZA/nrz-cli/commit/3200058225bd3d9eb82ea253ffda303d6ecc9f0a))
- **deploy:** conform functions publish payload to server contract at the wire ([f8c541b](https://github.com/ONREZA/nrz-cli/commit/f8c541bfcb6611e62b9b040870d1b76991866c1a))
- **deploy:** conform build manifest to server contract at the wire ([37b4c1c](https://github.com/ONREZA/nrz-cli/commit/37b4c1c18fe0c6d38e0d26cbf524a9aef95e9317))
- **cli:** add route pipeline contract support ([999110a](https://github.com/ONREZA/nrz-cli/commit/999110ae0a915947a86fca4b01174e5e3123d5de))
- **cli:** add ONREZA Functions ([f09d2ff](https://github.com/ONREZA/nrz-cli/commit/f09d2ff49a791d1a78a109041c75a7e68883a7ec))
- **release:** move release flow to dagger ([80bc0fe](https://github.com/ONREZA/nrz-cli/commit/80bc0feaa47af43c6039501e7e4a5adee7f9b574))

### 🔧 Changed

- update schemas ([d58ce98](https://github.com/ONREZA/nrz-cli/commit/d58ce98b3b63f93d8f5340c2a21751170e39dfb8))
- **deploy:** re-vendor trimmed manifest contract ([cbd7ffe](https://github.com/ONREZA/nrz-cli/commit/cbd7ffe5b995b3d1fe0d985c5accf62614e7bfc1))
- **ci:** update github actions ([f9b1b0c](https://github.com/ONREZA/nrz-cli/commit/f9b1b0ce1ace96422cd4ba70c662fc40786c8845))

### 🐛 Bug Fixes

- **cli:** report primary edge rules errors ([9f333ad](https://github.com/ONREZA/nrz-cli/commit/9f333ad5595a41b53ce12b395a77ef3ea800c593))
- **deploy:** harden source bundle artifact checks ([0d6ed7e](https://github.com/ONREZA/nrz-cli/commit/0d6ed7ec3ae93bf1bb793217baa19044581c165a))
- **build:** route SSR public assets through static layer ([14c9eb1](https://github.com/ONREZA/nrz-cli/commit/14c9eb1e608d2b1efce7070dab7a2028d4423792))
- **release:** publish draft releases by id ([fcc82ea](https://github.com/ONREZA/nrz-cli/commit/fcc82ea415cde4e016639db3eb9ee42f8540302e))
- **release:** restrict channels and prepare vendored deps ([ac362a5](https://github.com/ONREZA/nrz-cli/commit/ac362a5096cd336ac1443b6a56c8b725ce68be44))
- **ci:** install configured dagger version ([4d8eae7](https://github.com/ONREZA/nrz-cli/commit/4d8eae765100e8a8a75f140a38bf034811c8352b))

### ♻️ Changed

- **deploy:** single-source upload contract and bundle canonicalization ([58af0f4](https://github.com/ONREZA/nrz-cli/commit/58af0f4ca5b67ba23160074ff6a72caafa93e4d1))

## [0.33.0-beta.4] - 2026-06-10

### 🐛 Bug Fixes

- **deploy:** harden source bundle artifact checks ([0d6ed7e](https://github.com/ONREZA/nrz-cli/commit/0d6ed7ec3ae93bf1bb793217baa19044581c165a))
- **build:** route SSR public assets through static layer ([14c9eb1](https://github.com/ONREZA/nrz-cli/commit/14c9eb1e608d2b1efce7070dab7a2028d4423792))
- **release:** publish draft releases by id ([fcc82ea](https://github.com/ONREZA/nrz-cli/commit/fcc82ea415cde4e016639db3eb9ee42f8540302e))
- **release:** restrict channels and prepare vendored deps ([ac362a5](https://github.com/ONREZA/nrz-cli/commit/ac362a5096cd336ac1443b6a56c8b725ce68be44))
- **ci:** install configured dagger version ([4d8eae7](https://github.com/ONREZA/nrz-cli/commit/4d8eae765100e8a8a75f140a38bf034811c8352b))

### ✨ Features

- **deploy:** conform functions publish payload to server contract at the wire ([f8c541b](https://github.com/ONREZA/nrz-cli/commit/f8c541bfcb6611e62b9b040870d1b76991866c1a))
- **deploy:** conform build manifest to server contract at the wire ([37b4c1c](https://github.com/ONREZA/nrz-cli/commit/37b4c1c18fe0c6d38e0d26cbf524a9aef95e9317))
- **cli:** add route pipeline contract support ([999110a](https://github.com/ONREZA/nrz-cli/commit/999110ae0a915947a86fca4b01174e5e3123d5de))
- **cli:** add ONREZA Functions ([f09d2ff](https://github.com/ONREZA/nrz-cli/commit/f09d2ff49a791d1a78a109041c75a7e68883a7ec))
- **release:** move release flow to dagger ([80bc0fe](https://github.com/ONREZA/nrz-cli/commit/80bc0feaa47af43c6039501e7e4a5adee7f9b574))

### 🔧 Changed

- **deploy:** re-vendor trimmed manifest contract ([cbd7ffe](https://github.com/ONREZA/nrz-cli/commit/cbd7ffe5b995b3d1fe0d985c5accf62614e7bfc1))
- **ci:** update github actions ([f9b1b0c](https://github.com/ONREZA/nrz-cli/commit/f9b1b0ce1ace96422cd4ba70c662fc40786c8845))

### ♻️ Changed

- **deploy:** single-source upload contract and bundle canonicalization ([58af0f4](https://github.com/ONREZA/nrz-cli/commit/58af0f4ca5b67ba23160074ff6a72caafa93e4d1))

## [0.33.0-beta.3] - 2026-06-09

### 🐛 Bug Fixes

- **build:** route SSR public assets through static layer ([14c9eb1](https://github.com/ONREZA/nrz-cli/commit/14c9eb1e608d2b1efce7070dab7a2028d4423792))
- **release:** publish draft releases by id ([fcc82ea](https://github.com/ONREZA/nrz-cli/commit/fcc82ea415cde4e016639db3eb9ee42f8540302e))
- **release:** restrict channels and prepare vendored deps ([ac362a5](https://github.com/ONREZA/nrz-cli/commit/ac362a5096cd336ac1443b6a56c8b725ce68be44))
- **ci:** install configured dagger version ([4d8eae7](https://github.com/ONREZA/nrz-cli/commit/4d8eae765100e8a8a75f140a38bf034811c8352b))

### ✨ Features

- **cli:** add route pipeline contract support ([999110a](https://github.com/ONREZA/nrz-cli/commit/999110ae0a915947a86fca4b01174e5e3123d5de))
- **cli:** add ONREZA Functions ([f09d2ff](https://github.com/ONREZA/nrz-cli/commit/f09d2ff49a791d1a78a109041c75a7e68883a7ec))
- **release:** move release flow to dagger ([80bc0fe](https://github.com/ONREZA/nrz-cli/commit/80bc0feaa47af43c6039501e7e4a5adee7f9b574))

### 🔧 Changed

- **ci:** update github actions ([f9b1b0c](https://github.com/ONREZA/nrz-cli/commit/f9b1b0ce1ace96422cd4ba70c662fc40786c8845))

## [0.33.0-beta.2] - 2026-06-05

### 🐛 Bug Fixes

- **release:** publish draft releases by id ([fcc82ea](https://github.com/ONREZA/nrz-cli/commit/fcc82ea415cde4e016639db3eb9ee42f8540302e))
- **release:** restrict channels and prepare vendored deps ([ac362a5](https://github.com/ONREZA/nrz-cli/commit/ac362a5096cd336ac1443b6a56c8b725ce68be44))
- **ci:** install configured dagger version ([4d8eae7](https://github.com/ONREZA/nrz-cli/commit/4d8eae765100e8a8a75f140a38bf034811c8352b))

### ✨ Features

- **cli:** add ONREZA Functions ([f09d2ff](https://github.com/ONREZA/nrz-cli/commit/f09d2ff49a791d1a78a109041c75a7e68883a7ec))
- **release:** move release flow to dagger ([80bc0fe](https://github.com/ONREZA/nrz-cli/commit/80bc0feaa47af43c6039501e7e4a5adee7f9b574))

### 🔧 Changed

- **ci:** update github actions ([f9b1b0c](https://github.com/ONREZA/nrz-cli/commit/f9b1b0ce1ace96422cd4ba70c662fc40786c8845))

## [0.33.0-beta.1] - 2026-06-05

### 🐛 Bug Fixes

- **release:** restrict channels and prepare vendored deps ([ac362a5](https://github.com/ONREZA/nrz-cli/commit/ac362a5096cd336ac1443b6a56c8b725ce68be44))
- **ci:** install configured dagger version ([4d8eae7](https://github.com/ONREZA/nrz-cli/commit/4d8eae765100e8a8a75f140a38bf034811c8352b))

### ✨ Features

- **cli:** add ONREZA Functions ([f09d2ff](https://github.com/ONREZA/nrz-cli/commit/f09d2ff49a791d1a78a109041c75a7e68883a7ec))
- **release:** move release flow to dagger ([80bc0fe](https://github.com/ONREZA/nrz-cli/commit/80bc0feaa47af43c6039501e7e4a5adee7f9b574))

### 🔧 Changed

- **ci:** update github actions ([f9b1b0c](https://github.com/ONREZA/nrz-cli/commit/f9b1b0ce1ace96422cd4ba70c662fc40786c8845))

## [0.33.0-beta.0] - 2026-06-05

### 🐛 Bug Fixes

- **release:** restrict channels and prepare vendored deps ([ac362a5](https://github.com/ONREZA/nrz-cli/commit/ac362a5096cd336ac1443b6a56c8b725ce68be44))
- **ci:** install configured dagger version ([4d8eae7](https://github.com/ONREZA/nrz-cli/commit/4d8eae765100e8a8a75f140a38bf034811c8352b))

### ✨ Features

- **cli:** add ONREZA Functions ([f09d2ff](https://github.com/ONREZA/nrz-cli/commit/f09d2ff49a791d1a78a109041c75a7e68883a7ec))
- **release:** move release flow to dagger ([80bc0fe](https://github.com/ONREZA/nrz-cli/commit/80bc0feaa47af43c6039501e7e4a5adee7f9b574))

### 🔧 Changed

- **ci:** update github actions ([f9b1b0c](https://github.com/ONREZA/nrz-cli/commit/f9b1b0ce1ace96422cd4ba70c662fc40786c8845))

## [0.32.4] - 2026-05-28

### 🐛 Bug Fixes

- **deploy:** preserve detection precedence ([e756abd](https://github.com/ONREZA/nrz-cli/commit/e756abda2c864a0075515e9d35935011a5cfb40a))

## [0.32.3] - 2026-05-18

### 🐛 Bug Fixes

- **deploy:** embed source bundle manifest metadata ([7280a79](https://github.com/ONREZA/nrz-cli/commit/7280a791114bee98681ce5eaa24bc6999c179e8a))

## [0.32.2] - 2026-05-18

### 🐛 Bug Fixes

- **deploy:** remove legacy pack manifest contract ([a063b4a](https://github.com/ONREZA/nrz-cli/commit/a063b4a54592fd11449e2b52f0582c5c05157075))

## [0.32.1] - 2026-05-18

### 🐛 Bug Fixes

- **deploy:** serialize hardlinked source files ([bd253e1](https://github.com/ONREZA/nrz-cli/commit/bd253e1f7e0d4c21d10e409a89a9c64edfafceef))

## [0.32.0] - 2026-05-17

### ✨ Features

- **config:** explain effective project configuration ([cd80038](https://github.com/ONREZA/nrz-cli/commit/cd800381cac3db3658dd6f2e84b596ef4783f9a2))

### 🐛 Bug Fixes

- **config:** unify effective project configuration ([79a6f78](https://github.com/ONREZA/nrz-cli/commit/79a6f786fe6c799ae27344ef5f6322f30f6751cf))
- **deploy:** validate middleware code hashes ([1579c81](https://github.com/ONREZA/nrz-cli/commit/1579c817ea00eeddaff25e3f5cff52ab0231d101))

### ✅ Testing

- **deploy:** cover invalid source symlink targets ([7a0c51c](https://github.com/ONREZA/nrz-cli/commit/7a0c51ce14dadbe9245287b7de9aad0e1f4d1874))

## [0.31.3] - 2026-05-16

### 🐛 Bug Fixes

- **deploy:** validate source bundle symlink targets ([d3fc506](https://github.com/ONREZA/nrz-cli/commit/d3fc506c7c5e8ff56ea63f2c9e3a678fe7936586))

## [0.31.2] - 2026-05-16

### 🐛 Bug Fixes

- **deploy:** harden source bundle build handling ([689a35f](https://github.com/ONREZA/nrz-cli/commit/689a35f8ed27905d61dd74aad237956d12707fb6))

## [0.31.1] - 2026-05-15

### 🐛 Bug Fixes

- **deploy:** harden source bundle upload retries ([b7dd5a8](https://github.com/ONREZA/nrz-cli/commit/b7dd5a8b2225777be118a55b09bdf8f81944a5d1))

## [0.31.0] - 2026-05-15

### ✨ Features

- **deploy:** upload source bundle artifacts ([9cef9bc](https://github.com/ONREZA/nrz-cli/commit/9cef9bcb27dd9dc95216a0b08a1de3507b6cb158))

### 🐛 Bug Fixes

- **deploy:** align source bundle multipart threshold ([d955a48](https://github.com/ONREZA/nrz-cli/commit/d955a48b7cc27f70cc2a8a76f5e92bb167e041b9))
- **deploy:** align source bundle middleware digest ([030d55a](https://github.com/ONREZA/nrz-cli/commit/030d55ad4764a139d69b5f1b4f0113f91921783f))

## [0.30.1] - 2026-05-10

### 🐛 Bug Fixes

- **deploy:** validate compute bundle files ([ebb4ff7](https://github.com/ONREZA/nrz-cli/commit/ebb4ff7ca6d668c7e0e8ba80ad6ef74a984bf813))

## [0.30.0] - 2026-05-03

### ⚠️ BREAKING CHANGES

- **deploy:** switch to blob CAS upload contract, drop brotli pre-compression ([928e275](https://github.com/ONREZA/nrz-cli/commit/928e275a84c4f12152bf5bfda6c42f9ef983d002))

### 🐛 Bug Fixes

- **deploy:** sync artifact upload contracts ([4b39978](https://github.com/ONREZA/nrz-cli/commit/4b39978d1e3cf60469803bdb5d656799ac7c94e0))
- **deploy:** sync deployment artifacts cli contract ([31c7151](https://github.com/ONREZA/nrz-cli/commit/31c7151138103408a91c9a388609ceffbed2a548))
- **deploy:** align upload contract with DEP-326 server schema ([727eeb2](https://github.com/ONREZA/nrz-cli/commit/727eeb22d1ae59d859d5d13376602bd87765af31))

### ♻️ Changed

- **deploy:** tighten manifest resolution and bundle construction ([9ad5eeb](https://github.com/ONREZA/nrz-cli/commit/9ad5eebd389f2342781737268d2f01e472218835))

## [0.29.4] - 2026-05-02

### 🐛 Bug Fixes

- **deploy:** keep process artifact diagnostics on full scan ([8ddd2ca](https://github.com/ONREZA/nrz-cli/commit/8ddd2caf6d31253383331a97fa2dbcc37d72dc2b))

## [0.29.3] - 2026-04-30

### 🐛 Bug Fixes

- **build:** refine Next user output artifacts ([777e97e](https://github.com/ONREZA/nrz-cli/commit/777e97e3dc2342d48527fbe3afafbc0bec759e7c))

## [0.29.2] - 2026-04-30

### 🐛 Bug Fixes

- **deploy:** restore source-aware build detection ([de0bf33](https://github.com/ONREZA/nrz-cli/commit/de0bf335f043fe9cb842f15a216fd1f653a1fd81))

## [0.29.1] - 2026-04-30

### 🐛 Bug Fixes

- **build:** handle nested Next standalone bundles ([f7eca76](https://github.com/ONREZA/nrz-cli/commit/f7eca76f7729b0287d196d6d5555bc737fc8055b))

## [0.29.0] - 2026-04-29

### ✨ Features

- **deploy:** respect build setting source metadata ([06691d2](https://github.com/ONREZA/nrz-cli/commit/06691d282d81957409d9d4fbe3a78a519f0cdced))

### 🐛 Bug Fixes

- **build:** honor output directory source precedence ([f1e526d](https://github.com/ONREZA/nrz-cli/commit/f1e526dd19cb68f4dbec430a9657d9dacea4b617))

## [0.28.1] - 2026-04-29

### 🐛 Bug Fixes

- **deploy:** respect configured framework preset ([8eb20b7](https://github.com/ONREZA/nrz-cli/commit/8eb20b7e83f58d42314eb9d3a0da2cf973d301a8))

## [0.28.0] - 2026-04-24

### ✨ Features

- **deploy:** emit structured error_code for user-fault failures ([201f6c6](https://github.com/ONREZA/nrz-cli/commit/201f6c604689ff0612b0a5a165c01d1490247714))

## [0.27.0] - 2026-04-21

### ✨ Features

- **deploy:** retry S3 uploads on transient failures ([3119290](https://github.com/ONREZA/nrz-cli/commit/311929012fb373853a5d1fbcc9dd1ae37e5a9917))

## [0.26.0] - 2026-04-21

### ✨ Features

- **deploy:** preserve empty directories in bundle ([3463aee](https://github.com/ONREZA/nrz-cli/commit/3463aee74ace468b6c5877ee37f720d1b466c285))

### 🐛 Bug Fixes

- **deploy:** make broken-symlink error message generic ([86bc690](https://github.com/ONREZA/nrz-cli/commit/86bc6900902b677024df514f93589e79987c978f))

## [0.25.0] - 2026-04-21

### ✨ Features

- **deploy:** preserve relative symlinks in bundle for pnpm layouts ([2c877f7](https://github.com/ONREZA/nrz-cli/commit/2c877f797199d18e21123b7be718c97eaeb8cfa8))

## [0.24.1] - 2026-04-17

### 🐛 Bug Fixes

- **deploy:** enforce strict entry validation for all SSR frameworks ([32a521a](https://github.com/ONREZA/nrz-cli/commit/32a521a099c2c7e6f06fdb0f27426be5f573f542))
- **deploy:** surface silent failures in entry detection ([4e39fbf](https://github.com/ONREZA/nrz-cli/commit/4e39fbf84038f92f92ce3af8f24a5b71b40a9593))
- **deploy:** detect Workers/Oxygen target and fix TSS/Hydrogen paths ([b0e49d5](https://github.com/ONREZA/nrz-cli/commit/b0e49d598c5cb767fb64462754341b10c3d7db75))

## [0.24.0] - 2026-04-12

### ✨ Features

- **deploy:** add TanStack Start, Hydrogen presets and fix framework detection ([7626f9e](https://github.com/ONREZA/nrz-cli/commit/7626f9e886a8972db93a2184eabf0a8f106c55c8))

## [0.23.0] - 2026-04-05

### ✨ Features

- **deploy:** compute per-file SHA-256 hash for edge cache deduplication ([612e678](https://github.com/ONREZA/nrz-cli/commit/612e6788bf5ae300f3232f4131d6dee603e74026))
- **deploy:** auto-enable Next.js standalone and copy Prisma external packages ([05b1892](https://github.com/ONREZA/nrz-cli/commit/05b189299f5196d5eac4147bd83304a0809d34a3))

### 📚 Documentation

- task spec for per-file SHA-256 hashing during deploy ([32b7159](https://github.com/ONREZA/nrz-cli/commit/32b71597060f1590011390c08534ff3ec2237b96))

## [0.22.0] - 2026-04-04

### ✨ Features

- **db:** replace D1 (SQLite) with managed PostgreSQL (kaiki) ([68a4b31](https://github.com/ONREZA/nrz-cli/commit/68a4b311efb7a3706e59d71e0c6bf9e0c30f5a48))
- **deploy:** auto-detect Prisma and run prisma generate as pre-build step ([f8f92a3](https://github.com/ONREZA/nrz-cli/commit/f8f92a3161f256587411857f930b494f87555189))

## [0.21.0] - 2026-03-14

### ✨ Features

- **cli:** structured error codes and install stderr visibility ([97a8c34](https://github.com/ONREZA/nrz-cli/commit/97a8c348e2fe72bd4330c9ebcd384bdd2e62a1bc))

### 🐛 Bug Fixes

- **cli:** skip None fields in JSON serialization ([57c4386](https://github.com/ONREZA/nrz-cli/commit/57c438611d47557d2b9304bbca41a374308abc18))

## [0.20.0] - 2026-03-06

### ✨ Features

- **cli:** add monorepo detection with --app deploy flag ([62e73eb](https://github.com/ONREZA/nrz-cli/commit/62e73ebd553065e8d86fbcd18b80268afceee8da))
- **cli:** add P3.4 SSR improvements and P3.5 framework presets ([c321288](https://github.com/ONREZA/nrz-cli/commit/c321288c9d58b3db7bc93b26aeaf3f3e74b18793))
- **cli:** add SolidStart, Qwik City, Analog framework detection ([b613465](https://github.com/ONREZA/nrz-cli/commit/b6134654d5e21c92b16be8bd7be691b4973643c1))
- **build:** auto-generate SSR manifests for Nuxt, SvelteKit, Remix, React Router, Astro ([ec3c971](https://github.com/ONREZA/nrz-cli/commit/ec3c971f956d2abb863cdcc031b605b47cf1970a))
- **cli:** add Express, Fastify, NestJS, Koa, AdonisJS, H3, Nitro framework detection ([43524cd](https://github.com/ONREZA/nrz-cli/commit/43524cdcae04aac042f283c872474aeaa8b44fec))
- **cli:** add filesystem abstraction for remote framework detection ([c02c1dc](https://github.com/ONREZA/nrz-cli/commit/c02c1dc20a47321344f4369fa10eb708fecd50fb))
- **cli:** add React Router v7, Hono, and Elysia framework detection ([b45c442](https://github.com/ONREZA/nrz-cli/commit/b45c4425912564d40fe3ee5868b793145d547b45))
- **cli:** add Remix framework support, remove deprecated adapter detection ([0a21fed](https://github.com/ONREZA/nrz-cli/commit/0a21fed73d75125cda2ab24e7568781731fbe754))

### 🐛 Bug Fixes

- **cli:** improve detection reliability and precision ([844cb44](https://github.com/ONREZA/nrz-cli/commit/844cb44c354316f460cf718afa83135c7ad869c3))
- **cli:** improve SSR analysis precision, add deploy diagnostics for new frameworks ([d09a6a5](https://github.com/ONREZA/nrz-cli/commit/d09a6a52fe61f4d3037d9478d6c2913e7d677fff))
- **cli:** remove adapter references from error messages and user-facing text ([78a53a5](https://github.com/ONREZA/nrz-cli/commit/78a53a5c11f47e6f69342c4048a055c3026ed95f))

### 📚 Documentation

- mark P0 and P2 as done in ROADMAP.md ([454925a](https://github.com/ONREZA/nrz-cli/commit/454925a1862f1e5e0161a4178e5ef6b7cda9faab))

### ✅ Testing

- **cli:** add detect_config_files test coverage ([6f2cfe7](https://github.com/ONREZA/nrz-cli/commit/6f2cfe75666f147298bcb23030fbfd7790dae96a))

## [0.19.2] - 2026-03-04

### 🐛 Bug Fixes

- **deploy:** use correct stream level for stderr logging in build output ([22acaa3](https://github.com/ONREZA/nrz-cli/commit/22acaa35c571e6fcaa43a3aefa56c78607ccaa3a))

## [0.19.1] - 2026-03-04

### 🐛 Bug Fixes

- **deploy:** use correct stream level for stderr logging in build output ([24fc2a7](https://github.com/ONREZA/nrz-cli/commit/24fc2a7eaa1981dd245265848f286be1ce3bfaef))

## [0.19.0] - 2026-03-04

### ✨ Features

- **cli:** add structured JSON logging phases, KV metadata/getMany/getWithMetadata, DB params alias ([28ee631](https://github.com/ONREZA/nrz-cli/commit/28ee631c1615d4757e02918a137906b12c430975))

## [0.18.0] - 2026-02-27

### ✨ Features

- **deploy:** fetch project settings from server as fallback for build/install/output ([f893806](https://github.com/ONREZA/nrz-cli/commit/f893806d717103acb6093aabd0cc5648564a5085))

## [0.17.2] - 2026-02-24

### 🐛 Bug Fixes

- **build:** copy Next.js metadata route .body files to public/ for CDN delivery ([1df86c0](https://github.com/ONREZA/nrz-cli/commit/1df86c0555745e846916ff1b8c6d669aec8933c0))

## [0.17.1] - 2026-02-23

### 🐛 Bug Fixes

- **deploy:** exclude COMPUTE files from file count limit for bundle deployments ([6e97eed](https://github.com/ONREZA/nrz-cli/commit/6e97eedd175f3f3c3a66c6c56230d87bc26a6c5b))

## [0.17.0] - 2026-02-23

### ✨ Features

- **build:** add Next.js standalone support with STATIC + COMPUTE layers ([bc89f7e](https://github.com/ONREZA/nrz-cli/commit/bc89f7e2a19db8cc039c42aa4c785a594edd4f3c))

## [0.16.0] - 2026-02-23

### ✨ Features

- **cli:** add --human/NRZ_HUMAN flag to force human-readable output in non-TTY ([c0b2dbb](https://github.com/ONREZA/nrz-cli/commit/c0b2dbb517d7c8b7143821736a3f5b1e84ee7dae))
- **build:** implement BUILD_OUTPUT_SPEC v1 manifest validation ([cbb0e25](https://github.com/ONREZA/nrz-cli/commit/cbb0e25d5f79c597a948f88f0ed6555db9629f43))

### 🐛 Bug Fixes

- **deploy:** sync MAX_FILES_PAID limit with server (2_000) ([cf3b67e](https://github.com/ONREZA/nrz-cli/commit/cf3b67e174cf6130dcad343808fb80f9ca7e5349))
- **deploy:** sync CLI with server manifest contract ([1561201](https://github.com/ONREZA/nrz-cli/commit/1561201b0aacf5626839e37f08f2c0d0f8ef3d74))

## [0.15.0] - 2026-02-22

### ✨ Features

- **deploy:** add health check path detection and configuration ([82dbd7b](https://github.com/ONREZA/nrz-cli/commit/82dbd7b47cb862b1cb12c618e6209a936e85ac03))
- **cli:** add user-facing skills and refresh repository docs ([62bc18e](https://github.com/ONREZA/nrz-cli/commit/62bc18e91ed9bd0af6338d847512a97fb4e0cc56))

## [0.14.0] - 2026-02-22

### ✨ Features

- **cli:** harden process fallback and runtime detect for unknown frameworks ([563a526](https://github.com/ONREZA/nrz-cli/commit/563a5267a432c1604b85e23d0cfc71387ec9df31))

## [0.13.4] - 2026-02-22

### 🐛 Bug Fixes

- harden process entrypoint detection and restage fmt fixes ([74106de](https://github.com/ONREZA/nrz-cli/commit/74106defeae65c93233dda44c020c96a06006f42))

## [0.13.3] - 2026-02-21

### 🐛 Bug Fixes

- upload urls validation while bundleUploadUrl is set ([f7978de](https://github.com/ONREZA/nrz-cli/commit/f7978de85043a2aeb3025707585c79f9ce5852e3))

## [0.13.2] - 2026-02-21

### 🐛 Bug Fixes

- error messages while uploading bundle ([9e2c457](https://github.com/ONREZA/nrz-cli/commit/9e2c4576f3eca7f2f9a7797c4624ad49ed2bfc90))

## [0.13.1] - 2026-02-21

### 🐛 Bug Fixes

- **deploy:** improve PROCESS deploy reliability and error messages ([07f7449](https://github.com/ONREZA/nrz-cli/commit/07f7449bdb81e7bddc03a375846868c91d711faa))

### 📚 Documentation

- **config:** update JSON schema and add onreza.toml field reference ([588dd34](https://github.com/ONREZA/nrz-cli/commit/588dd341b88d281383305345ef9db83ae9ef8a26))

## [0.13.0] - 2026-02-20

### ✨ Features

- **cli:** improve SSR detection for Next.js, Nuxt, SvelteKit and add Astro SSR ([923e854](https://github.com/ONREZA/nrz-cli/commit/923e85478507baef17b454ed8ba39319d3a19eb1))
- **deploy:** resolve entry point for PROCESS deployments without adapter ([be15c42](https://github.com/ONREZA/nrz-cli/commit/be15c42da40677c1ab080dccf0a8873aba3cfa2f))
- **deploy:** support STATIC/PROCESS deploy without adapter manifest ([a1b2ce7](https://github.com/ONREZA/nrz-cli/commit/a1b2ce7378b5cbd6ad54b7c24dc09e410f7fa4a3))

### 🐛 Bug Fixes

- **build:** improve framework detection accuracy and output dir resolution ([16b428e](https://github.com/ONREZA/nrz-cli/commit/16b428eae093cffac1ba958e69ac9d70dd853a01))

## [0.12.0] - 2026-02-20

### ✨ Features

- add install step to nrz deploy ([fe59ac7](https://github.com/ONREZA/nrz-cli/commit/fe59ac7e062d40f2b62acfc9a0296c921b74a7d4))

## [0.11.1] - 2026-02-20

### 🐛 Bug Fixes

- **ci:** glibc -> musl ([6c83c85](https://github.com/ONREZA/nrz-cli/commit/6c83c8556c13c9d80d1a1c08f7fb20be96f56b34))

## [0.11.0] - 2026-02-20

### ✨ Features

- **deploy:** add tar.zst bundle upload for PROCESS deployments ([464b121](https://github.com/ONREZA/nrz-cli/commit/464b1217202a31d1d4e042762920cbc3caebfb55))
- **deploy:** add --resume-deployment flag for builder mode ([964b4f4](https://github.com/ONREZA/nrz-cli/commit/964b4f42bbc59aec3d8c5d03846e60af72cd209a))
- **cli:** add framework detection module and `nrz detect` command ([1343967](https://github.com/ONREZA/nrz-cli/commit/1343967fe52ef3295befb3f5e7f534ab516ceffd))
- **cli:** support multiple --env targets for env commands ([a96619c](https://github.com/ONREZA/nrz-cli/commit/a96619c34ed17508d5b9d0c52eaaf2ebab2423b3))

## [0.10.0] - 2026-02-18

### ✨ Features

- **config:** add [env.declarations] for env var visibility and validation ([aa6464d](https://github.com/ONREZA/nrz-cli/commit/aa6464d9defb8402c91e3e28543abc4c7220d047))

## [0.9.0] - 2026-02-18

### ✨ Features

- **deploy:** add auto-build step with --skip-build flag ([e1711e0](https://github.com/ONREZA/nrz-cli/commit/e1711e08b406cc161e518b29365ce80991678862))
- **dev:** add --alias, --inspect, --inspect-brk flags ([1599550](https://github.com/ONREZA/nrz-cli/commit/15995508719930fc660a75c55436cb99d4fbc0e2))
- **config:** add build.command and dev.aliases to onreza.toml ([2598826](https://github.com/ONREZA/nrz-cli/commit/259882629b9ec2305c7ddaa87e26c7cff4ea3853))
- **cli:** add `nrz env push` command ([a4c4c55](https://github.com/ONREZA/nrz-cli/commit/a4c4c55386e2edcdfcd878d2a9ab20b3222c0abe))

### 🔧 Changed

- **config:** update JSON schema with build.command and dev.aliases ([0752ad3](https://github.com/ONREZA/nrz-cli/commit/0752ad3ecfc83587b9ca74d93bb69a55b8dc562b))

## [0.8.2] - 2026-02-17

### 🐛 Bug Fixes

- **cli:** unwrap API envelope in response parsing ([b92624f](https://github.com/ONREZA/nrz-cli/commit/b92624fa99f08466598a68c4119f44fa89c22afa))

## [0.8.1] - 2026-02-17

### ♻️ Changed

- **config:** remove project.json, make init local-first, add JSON Schema ([ac3ea67](https://github.com/ONREZA/nrz-cli/commit/ac3ea67ce339713c9921f19e3c34fec99fc70fae))

## [0.8.0] - 2026-02-17

### ✨ Features

- **config:** add onreza.toml project configuration ([cf63448](https://github.com/ONREZA/nrz-cli/commit/cf634481aace38cf6b901489db874e5288b9013c))

### 🐛 Bug Fixes

- **ci:** add rustfmt and clippy components to pinned toolchain ([3c78804](https://github.com/ONREZA/nrz-cli/commit/3c78804d9f2d3eb26caec93f1f11bb06ed583155))

### 🎨 Changed

- **cli:** reformat for rustfmt 1.92 ([d8445d1](https://github.com/ONREZA/nrz-cli/commit/d8445d1bc32236458d4c91c38ad94c334c185e50))

## [0.7.0] - 2026-02-17

### ✨ Features

- **db:** add environment selection and remote db reset ([7f91a59](https://github.com/ONREZA/nrz-cli/commit/7f91a59a4865ab9d4c2cb1f713c1bfae0e65265f))
- **db:** add D1 migration system and nrz init command ([3d34b4e](https://github.com/ONREZA/nrz-cli/commit/3d34b4ede7204aab646b30fe26533eb31e2d18bd))

### 🔧 Changed

- **ci:** pin Rust toolchain to 1.92.0 ([a358002](https://github.com/ONREZA/nrz-cli/commit/a3580025e5bff3eb7de6f57e34e7f565c10b9fc4))

## [0.6.0] - 2026-02-16

### ✨ Features

- **deploy:** replace tar.gz uploads with flat per-file uploads ([e943a74](https://github.com/ONREZA/nrz-cli/commit/e943a74db8b1730bb691d089d0d2f07adfa2a583))

### 🔧 Changed

- **deps:** upgrade rusqlite 0.38, reqwest 0.13, console 0.16, indicatif 0.18 ([e2a0ecd](https://github.com/ONREZA/nrz-cli/commit/e2a0ecd2ad6390438168a5b112bf181331ddada2))

## [0.5.0] - 2026-02-16

### ✨ Features

- **db:** add --file, stdin, and multi-statement support to db execute ([3495216](https://github.com/ONREZA/nrz-cli/commit/3495216cba36d3c4485fce64dd8d8ee337434bed))

## [0.4.0] - 2026-02-16

### ⚠️ BREAKING CHANGES

- **cli:** add full CRUD subcommands for nrz projects ([8a5a086](https://github.com/ONREZA/nrz-cli/commit/8a5a086b021dd26f16ae10aacd113915afa76789))

## [0.3.1] - 2026-02-16

### 🐛 Bug Fixes

- **cli:** align API structs with actual server responses ([c38c7f7](https://github.com/ONREZA/nrz-cli/commit/c38c7f767a8b708b89b2fbb466a5f69c43c386b1))
- **cli:** migrate from removed /v1/user/projects to workspace-scoped API ([83091b0](https://github.com/ONREZA/nrz-cli/commit/83091b05cb6b2699a6cb9daa11afc3f954444268))

## [0.3.0] - 2026-02-15

### ✨ Features

- **cli:** add multi-workspace token support ([b3a90a7](https://github.com/ONREZA/nrz-cli/commit/b3a90a7e2271d9514b4c0ca42891acf278dec38e))

## [0.2.1] - 2026-02-15

### 🐛 Bug Fixes

- **cli:** fix upgrade command failing to find release binaries ([93f5da9](https://github.com/ONREZA/nrz-cli/commit/93f5da99477fc68f699ee07940cd42f309c1067d))

## [0.2.0] - 2026-02-15

### ✨ Features

- **cli:** add projects, deployments, logs, env, domains, rollback commands ([91778d9](https://github.com/ONREZA/nrz-cli/commit/91778d94e8bfa208b83bd269b31ffd4c2040da3a))

## [0.1.7] - 2026-02-11

### 🔧 Changed

- **deps:** fix typo package-lock.json ([f476255](https://github.com/ONREZA/nrz-cli/commit/f4762555bd391da05a041eaeccdf986d78d596fb))
- update install scripts, add MIT license, update deps ([f3719e8](https://github.com/ONREZA/nrz-cli/commit/f3719e856d310fb656452662d7ab394a331c6fc5))

## [0.1.6] - 2026-02-11

### 🔧 Changed

- **deps:** update onreza-release to 2.6.2 ([f0eb7bb](https://github.com/ONREZA/nrz-cli/commit/f0eb7bbeb643eb508099337239d41021c554823d))

## [0.1.5] - 2026-02-11

### 🔧 Changed

- **deps:** update onreza-release to 2.6.1 ([a536a72](https://github.com/ONREZA/nrz-cli/commit/a536a72a5145b6d000622a9f1aad6325ac6afc6e))

## [0.1.4] - 2026-02-11

### 👷 CI/CD

- **release:** update onreza-release to 2.6.0, remove bun and stdout parsing workarounds ([2eb0020](https://github.com/ONREZA/nrz-cli/commit/2eb0020192fa990204f569aae38d7e645c2ecca9))

## [0.1.3] - 2026-02-11

### 🐛 Bug Fixes

- **dev:** use cfg(unix) for SIGTERM, fix Windows build ([dc8fd1c](https://github.com/ONREZA/nrz-cli/commit/dc8fd1c41f1940d6c1564fe58bad0306df13fed7))

## [0.1.2] - 2026-02-11

### 👷 CI/CD

- **release:** parse onreza-release output for job outputs ([a54667e](https://github.com/ONREZA/nrz-cli/commit/a54667e581f76c95c03288c69ab9a6c461665112))
- **release:** pass GITHUB_TOKEN to onreza-release step ([3d6cba8](https://github.com/ONREZA/nrz-cli/commit/3d6cba856d1c9e2a0586e0850a1970b98c72063b))
- **release:** add setup-bun for onreza-release ([cd21de4](https://github.com/ONREZA/nrz-cli/commit/cd21de409dd9cebb8b871ce322676fe515b1c89a))
- **release:** track package-lock.json, remove old CHANGELOG.md ([2324f20](https://github.com/ONREZA/nrz-cli/commit/2324f20b5a7e2e4603bd8929c014b95cc33d1acb))
- **release:** remove NPM_TOKEN, use trusted publishing (OIDC) ([e6aca95](https://github.com/ONREZA/nrz-cli/commit/e6aca95a39e9a6fc385b3e594ddb18652dcf4387))
- **release:** migrate to onreza-release ([f4d6897](https://github.com/ONREZA/nrz-cli/commit/f4d6897e9abb04f3426ab3f80582aa9ed2a790fb))

### 🔧 Changed

- **release:** v0.1.1 [skip ci] ([1826a96](https://github.com/ONREZA/nrz-cli/commit/1826a96b69a9b112ccfb218092f0abbd4861e2d8))
- rename npm package to @onreza/nrz ([fadb213](https://github.com/ONREZA/nrz-cli/commit/fadb213fcb502e25fbac24b24b22b99a0d152772))

## [0.1.1] - 2026-02-11

### 👷 CI/CD

- **release:** pass GITHUB_TOKEN to onreza-release step ([3d6cba8](https://github.com/ONREZA/nrz-cli/commit/3d6cba856d1c9e2a0586e0850a1970b98c72063b))
- **release:** add setup-bun for onreza-release ([cd21de4](https://github.com/ONREZA/nrz-cli/commit/cd21de409dd9cebb8b871ce322676fe515b1c89a))
- **release:** track package-lock.json, remove old CHANGELOG.md ([2324f20](https://github.com/ONREZA/nrz-cli/commit/2324f20b5a7e2e4603bd8929c014b95cc33d1acb))
- **release:** remove NPM_TOKEN, use trusted publishing (OIDC) ([e6aca95](https://github.com/ONREZA/nrz-cli/commit/e6aca95a39e9a6fc385b3e594ddb18652dcf4387))
- **release:** migrate to onreza-release ([f4d6897](https://github.com/ONREZA/nrz-cli/commit/f4d6897e9abb04f3426ab3f80582aa9ed2a790fb))

### 🔧 Changed

- rename npm package to @onreza/nrz ([fadb213](https://github.com/ONREZA/nrz-cli/commit/fadb213fcb502e25fbac24b24b22b99a0d152772))
