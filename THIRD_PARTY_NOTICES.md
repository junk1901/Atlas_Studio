# 옮겨 쓴 코드의 고지문

다른 프로젝트의 알고리즘을 Rust로 옮겨 쓴 부분과, 원본을 저장소에 넣어 함께 빌드하는 부분의 라이선스다. 라이브러리로 쓰는 의존성의 목록과 라이선스 전문은 [apps/desktop/src/licenses.txt](apps/desktop/src/licenses.txt)에 모은다. 앱의 설정에서 볼 수 있고 설치 폴더에도 들어간다.

## spritefusion-pixel-snapper

- 원본: <https://github.com/Hugo-Dz/spritefusion-pixel-snapper> 커밋 `02f9315d73`
- 옮긴 곳: `crates/processing/src/snap.rs`의 절단선 찾기와 칸별 다수결
- 바꾼 점: 칸 크기를 주기로 찾고, 투명도를 따로 다루며, 색 묶기를 없앴다

```text
MIT License

Copyright (c) 2025 Hugo Duprez

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the “Software”), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## PixelOE

- 원본: <https://github.com/KohakuBlueleaf/PixelOE> 커밋 `7ce444b36d`, Copyright 2024 KohakuBlueLeaf
- 옮긴 곳: `crates/processing/src/contrast.rs`의 윤곽선 굵게 하기, 색감 맞추기, 대비 보존 축소
- 바꾼 점: Python에서 Rust로 옮기고 OpenCV와 torch 계산을 직접 구현했다. 투명도 처리와 많이 줄일 때의 평균을 더했다. 색 수 줄이기와 채도 조절은 넣지 않았다
- 라이선스: Apache-2.0. 전문은 [licenses/PixelOE-Apache-2.0.txt](licenses/PixelOE-Apache-2.0.txt)

## xatlas

- 원본: <https://github.com/jpcy/xatlas> 커밋 `f700c7790a`, Copyright (c) 2018-2020 Jonathan Young
- 있는 곳: `crates/processing/vendor/xatlas/`의 `xatlas.cpp`와 `xatlas.h`. 옮겨 쓰지 않고 C++ 원본을 함께 빌드한다. `bridge.cpp`는 이 프로젝트의 코드다
- 바꾼 점: 조각을 나누는 동안에도 멈출 수 있게 `xatlas.cpp`에 묻는 줄을 넣었다. 고친 줄에는 `ATLAS STUDIO`라고 적었다
- 라이선스: MIT. 안에 든 thekla_atlas와 Fast-BVH는 MIT, OpenNL은 BSD-3-Clause다. 전문은 [licenses/xatlas.txt](licenses/xatlas.txt)
