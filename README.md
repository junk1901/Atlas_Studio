<p align="center">
  <img src="docs/design/banner.webp" alt="ATLAS STUDIO" width="100%">
</p>

<p align="center">
  <b>그림, 3D 모델, 소리를 게임에 바로 쓸 수 있는 파일로 만들어 주는 Windows 앱</b><br>
  에셋을 잘 몰라도 순서대로 따라가면 됩니다. 모든 파일은 내 컴퓨터에만 저장합니다.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-11-14171C?style=flat-square" alt="Windows 11">
  <img src="https://img.shields.io/badge/Rust-2024-14171C?style=flat-square" alt="Rust 2024">
  <img src="https://img.shields.io/badge/Tauri-2-14171C?style=flat-square" alt="Tauri 2">
  <img src="https://img.shields.io/badge/React-19-14171C?style=flat-square" alt="React 19">
</p>

## 네 단계로 끝납니다

| 1 가져오기 | 2 만들기 | 3 확인하기 | 4 내보내기 |
|---|---|---|---|
| 파일이나 폴더를 창에 끌어다 놓습니다. | 도트 그림, 시트, OGG로 바꿉니다. 원본은 그대로 둡니다. | 원본과 나란히 보고 쓸 것을 고릅니다. | 고른 것만 게임 폴더로 보냅니다. |

## 할 수 있는 일

<img src="docs/design/app-icon.webp" alt="" width="150" align="right">

### 그림

- **도트 그림**: 큰 그림을 정한 크기와 색에 맞춰 도트로 바꿉니다. 바꾸기 전에 미리 봅니다.
- **스프라이트 시트**: 여러 장을 한 장으로 묶고 움직임을 재생해 봅니다. PSD, Aseprite, SVG도 읽습니다.
- **배경 지우기**: 그림에서 배경만 투명하게 만듭니다. 단색 배경은 바로 지우고, 복잡한 배경은 AI 모델로 지웁니다. 모델은 허락을 받고 한 번만 내려받고, 그림은 내 컴퓨터에서만 처리합니다.
- **AI로 만들기**: PixelLab과 Retro Diffusion에 연결합니다. 만들기 전에 비용을 보여 주고 묻습니다.
- **캐릭터 파츠**: 몸에 머리카락, 옷, 장비를 겹쳐 한 벌을 만듭니다. 망토와 칼은 보는 방향에 따라 몸의 앞뒤를 알아서 바꾸고, 만든 뒤에도 파츠만 바꿀 수 있습니다.
- **이펙트**: 폭발이나 불꽃 그림을 게임에서 빛나게 겹칠지, 한 번만 보여 줄지 정합니다. Godot와 Unity에서도 그대로 보입니다. Effekseer로 만든 파일은 원본을 보관하고, 고쳐서 저장하면 새 결과로 가져옵니다.
- **타일셋**: 그림을 타일로 나누고, 잘못 잡은 칸을 알려 줍니다. 내보내면 Godot와 Unity에서 바로 맵을 칠할 수 있고, Tiled나 LDtk로 그릴 수도 있습니다. Tiled와 LDtk로 만든 맵 파일은 무엇이 들었는지 보여 주고 원본을 보관합니다.
- **버튼과 창, 아이콘**: 크게 늘려도 모서리가 뭉개지지 않게 늘어나는 부분을 정합니다. 2배, 3배, 4배로 키운 그림도 함께 내보내고, Godot와 Unity에서 바로 늘려 쓸 수 있습니다.
- **작업 순서**: 배경 지우기, 줄이기, 색 맞추기 같은 일을 차례로 저장해 두고 다른 그림에도 똑같이 합니다. 마음에 드는 결과에서 "이 순서 저장하기"를 눌러도 됩니다. 순서와 그림 규격은 파일로 보내 다른 PC에서도 씁니다. 중간에 멈추게 해 두면, 배경이 잘 지워졌는지 보고 마음에 드는 그림만 이어서 합니다.

### 3D

- **3D에서 2D로**: 3D 모델을 여러 방향과 동작으로 그려 도트 시트로 만듭니다.
- **3D 준비**: 앞, 옆, 뒤 그림을 묶어 크기를 맞추고 어긋난 곳을 찾습니다. 빙 돌려 찍은 영상에서 방향별 그림을 꺼냅니다.
- **기본 모델**: 캐릭터나 옷의 출발점으로 쓸 3D 모델을 종류별로 모아 둡니다. 성별, 나이, 키, 체격을 골라 뼈대가 있는 몸을 만들 수도 있습니다.
- **동작 입히기**: Mixamo 같은 곳에서 받은 걷기, 뛰기 동작을 키와 체형이 다른 모델에 입힙니다.
- **붙이기**: 옷, 머리카락, 장비를 몸에 붙이고, 앉거나 달릴 때 몸이 옷을 뚫고 나오는 곳을 찾아 줍니다.
- **모델 가볍게 하기**: 3D 모델의 면을 줄이고, 원래 모델과 나란히 놓고 얼마나 달라졌는지 보여 줍니다.
- **면 다시 짜기**: AI가 만들었거나 스캔한 모델의 뒤죽박죽인 면을 고르게 새로 짜고, 여러 자세로 구부려 보며 쓸지 정합니다.
- **UV 펼치기**: 새 텍스처를 입힐 수 있게 모델의 겉면을 그림 한 장에 펼치고, 고르게 펴졌는지 바둑판으로 보여 줍니다.
- **텍스처 만들기**: 여러 재질과 줄이기 전의 굴곡을 그림 한 벌로 옮기고, 모델을 Godot, Unity, Unreal이 읽는 텍스처와 함께 내보냅니다.
- **한 번에 하기**: 붙이기, 동작 입히기, 가볍게 하기, 도트 그림 그리기를 골라 두면 차례로 이어서 합니다. 단계마다 결과가 남고, 고쳐서 다시 하면 바뀐 단계부터 합니다.

### 소리와 폰트

- **소리**: WAV, MP3, M4A, FLAC, OGG를 파형으로 보며 자르고, 크기를 맞추고, 이음매 없이 반복하게 해 OGG로 바꿉니다. Godot에서는 저절로 반복합니다.
- **폰트**: TTF와 OTF로 글자를 써 보고, 한글이 몇 자 들었는지와 게임에 넣어도 되는지를 보여 줍니다. 라이선스를 적지 않은 폰트는 내보내지 않습니다.

### 게임으로 보내기

- **Godot로 내보내기**: 캐릭터와 움직이는 그림을 Godot 장면으로 함께 내보냅니다. 게임 폴더에 넣고 끌어다 놓으면 방향별 동작이 나뉘어 있고, 발 위치도 맞습니다.
- **Unity로 내보내기**: 도트가 흐려지지 않는 설정과, 방향별 동작이 든 프리팹을 함께 내보냅니다. Assets 폴더에 넣고 끌어다 놓으면 됩니다.
- **검사**: 크기, 색, 투명도, 3D 모델의 결함을 살펴 문제가 있으면 알려 줍니다.
- **출처 기록**: 누가 만들었고 어떻게 써도 되는지 남깁니다. 파는 게임에는 확인된 것만 내보냅니다.

### 관리

- **찾기와 지우기**: 이름과 태그로 찾습니다. 지운 에셋은 되살릴 수 있고, 아무 데도 안 쓰는 파일은 설정에서 정리합니다.
- **다른 프로젝트에서 가져오기**: 다른 게임에서 쓰기로 한 에셋을 골라 그대로 씁니다. 용량은 늘지 않고, 한쪽을 고쳐도 다른 쪽은 바뀌지 않습니다.
- **백업**: 라이브러리를 USB나 다른 드라이브에 복사해 두고, PC가 고장 나거나 바뀌어도 그때 모습으로 되살립니다. 두 번째부터는 새로 생긴 것만 복사합니다.
- **키보드로 쓰기**: 마우스 없이 Tab과 Enter로 처음부터 끝까지 합니다. 목록에서는 화살표로 옮기고 Enter로 열고 스페이스로 고릅니다. 글자가 작으면 Ctrl과 +로 키우고, Ctrl과 0으로 되돌립니다.

## 함께 쓰는 프로그램

없어도 앱은 켜집니다. 설치되어 있으면 앱이 자동으로 찾습니다.

| 프로그램 | 필요한 때 |
|---|---|
| [Blender 5.2 LTS](https://www.blender.org/) | 3D 모델을 그림으로 그릴 때, FBX·OBJ·BLEND를 GLB로 바꿀 때 |
| [MPFB](https://extensions.blender.org/add-ons/mpfb/) (Blender 애드온) | 체형을 골라 몸을 만들 때 |
| [FFmpeg](https://ffmpeg.org/) | 소리를 OGG로 바꿀 때, 영상에서 그림을 꺼낼 때 |
| [Effekseer](https://effekseer.github.io/en/) | Effekseer 이펙트 파일을 고칠 때. 설정에서 직접 골라야 합니다 |
| [Aseprite](https://www.aseprite.org/) | 앱이 직접 읽지 못하는 ASE 파일을 펼칠 때 |

## 설치하기

개인용으로 만들고 있어 설치 파일을 따로 배포하지 않습니다. 아래 [개발](#개발)에 적은 것을 갖춘 뒤 직접 만듭니다. 몇 분 걸립니다.

```powershell
npm --prefix apps/desktop ci
npm --prefix apps/desktop run tauri build
```

`target\release\bundle\nsis` 폴더에 `ATLAS STUDIO_<버전>_x64-setup.exe`가 생깁니다. 서명하지 않은 파일이라 Windows가 "PC를 보호했습니다"라고 하면 "추가 정보"와 "실행"을 차례로 누릅니다.

- **업데이트**: 새 설치 파일로 덮어 설치하면 됩니다. 에셋과 설정이 그대로 남습니다. 예전 이름인 Asset Studio도 바꿔 줍니다. 새 버전으로 한 번 연 라이브러리는 예전 버전에서 열리지 않을 수 있습니다.
- **제거**: 에셋은 남습니다. 설정까지 지우면 앱 설정과 내려받은 모델이 지워지고, 에셋 폴더는 다시 설치한 뒤 첫 화면에서 고르면 그대로 열립니다.
- **생성 서비스의 키**는 제거해도 Windows에 남습니다. 지우려면 제거하기 전에 앱 설정에서 지웁니다.

## 지금 상태

계획한 여섯 단계를 거의 마쳤습니다. 계획에 남은 것은 유료 서비스를 써야 하는 확인 두 가지입니다. Tripo로 실제 모델을 만들어 재는 시험과, Retro Diffusion으로 그림을 한 장 만들어 보는 일입니다. 다른 PC에서 설치해 보는 것처럼 아직 확인하지 못한 점은 단계별 검증 결과에 적어 두었습니다.

| 단계 | 내용 | 상태 | 검증 결과 |
|---|---|---|---|
| 1 | 가져오기부터 내보내기까지 | 완료 | [phase1.md](docs/verification/phase1.md) |
| 2 | 대량 처리와 도트 품질 | 완료. PixelLab은 실제로 만들어 봤고 Retro Diffusion은 아직 | [phase2.md](docs/verification/phase2.md) |
| 3A | 3D 모델을 2D로, 화면 전체 정리 | 완료 | [phase3.md](docs/verification/phase3.md) |
| 3B | 그림에서 3D 준비 | Tripo로 실제 모델을 만들어 재는 시험만 남음 | [phase3.md](docs/verification/phase3.md) |
| 3C | 몸, 동작, 붙이기, 면과 텍스처 | 완료 | [phase3.md](docs/verification/phase3.md) |
| 4 | 작업 순서와 다시 쓰기 | 완료 | [phase4.md](docs/verification/phase4.md) |
| 5 | 소리, 타일, UI와 폰트, 캐릭터 파츠, 이펙트, Godot와 Unity로 내보내기 | 완료 | [phase5.md](docs/verification/phase5.md) |
| 6 | 백업과 되살리기, 파일 정리, 설치와 업데이트, 접근성, 속도, 고지문 | 완료 | [phase6.md](docs/verification/phase6.md) |

## 문서

- [구현 계획](docs/implementation-plan.md), [기능 명세](docs/feature-specification.md), [수용 기준](docs/acceptance.md)
- [아키텍처](docs/architecture.md), [설계 결정 기록](docs/adr/README.md), [디자인 자료](docs/design/atlas-studio.md)
- [PixelLab과 Retro Diffusion을 MCP로 쓰기](docs/mcp-pixel-services.md)
- [들어 있는 오픈소스와 라이선스](apps/desktop/src/licenses.txt), [옮겨 쓴 코드](THIRD_PARTY_NOTICES.md)

## 개발

필요한 것: Rust(버전은 `rust-toolchain.toml`), Node 24, VS Build Tools 2022, `cargo install cargo-deny --locked`

```powershell
./scripts/check.ps1
```

앱을 진짜로 띄워 화면까지 확인하는 시험은 `scripts/smoke_app.mjs`, `smoke_a11y.mjs`, `smoke_ui.mjs`입니다. 쓰는 법은 각 파일의 첫 줄에 있습니다.

의존성을 바꾸면 고지 파일을 다시 만듭니다. 잊으면 위의 점검이 실패합니다.

```powershell
node scripts/notices.mjs
```

속도가 느려졌는지는 따로 잽니다(약 1분). 정한 시간보다 20% 넘게 느리면 실패합니다.

```powershell
cargo run --release -p studio-workflow --example bench
```
