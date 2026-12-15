<div align="center">

<img src="docs/assets/icon.png" width="88" alt="">

# DeskBoard

**모니터 한쪽에 늘 떠 있는 큰 메모 판**

빈 곳을 더블클릭하면 메모가 생기고, 새벽 4시가 지나면 어제 판이 날짜별로 정리됩니다.<br>
남겨야 할 것(고정 메모, 체크 안 된 할 일, 퇴근 직전에 쓴 메모)만 오늘 판에 그대로 남습니다.

**[⬇ Windows x64 설치 파일 (1.0.0)](https://github.com/knowgyu/DeskBoard-release/releases/latest/download/DeskBoard-win-x64-setup.exe)** · [릴리즈 노트와 SHA-256](https://github.com/knowgyu/DeskBoard-release/releases/latest)

<img src="docs/assets/board-light.png" alt="DeskBoard 판: 왼쪽 달력, 가운데 메모, 오른쪽 오늘 시간표">

</div>

## 이런 분께

- 모니터가 여러 대라 **한 대는 메모 판으로** 띄워 두고 싶은 분
- 포스트잇처럼 **아무 데나 툭툭** 적되, 노션처럼 체크리스트·표·코드도 쓰고 싶은 분
- 퇴근 전에 **내일 할 일**을 적어 두고, 아침에 그대로 이어서 보고 싶은 분
- 메모가 끝없이 쌓이는 게 싫은 분. 지난 메모는 날짜별 보관함에서 찾으면 됩니다.

## 할 수 있는 것

| | |
|---|---|
| **자유 배치 판** | 끝없는 판에 메모를 아무 데나 둡니다. 가까이 가면 옆 메모에 자석처럼 붙고, `Alt`를 누르면 자유롭게 놓입니다. |
| **Notion식 편집** | `/`로 제목·체크리스트·표·인용·코드 블록을 넣습니다. 저장은 메모마다 `.md` 파일이라 앱이 없어도 읽을 수 있습니다. |
| **하루 넘기기** | 새벽 4시(설정 가능)에 판이 정리됩니다. PC를 꺼 두었으면 다음에 켤 때 정리합니다. |
| **오늘 시간표** | 오른쪽 07~19시 시간표. 빈 칸을 끌면 그 길이만큼 일정이 생기고, 메모를 끌어다 놓으면 연결됩니다. 시작 5분 전에 알려 줍니다. |
| **알림** | 메모 귀퉁이 종에서 10분·30분·1시간 뒤나 시각을 고릅니다. 메모에 `16:00`, `오후 3시`처럼 적으면 알림을 걸지 물어봅니다. |
| **꺼내 두기** | 메모를 판 밖으로 끌면 다른 모니터에 따로 떠 있는 작은 창이 됩니다. 늘 위에 떠 있고, 제목을 두 번 누르면 한 줄로 접힙니다. |
| **붙여넣기·끌어넣기** | 캡처 이미지·글·링크를 `Ctrl+V`, 파일은 끌어다 놓으면 메모가 됩니다. 파일 메모를 두 번 누르면 원본이 열립니다. |
| **검색** | `Ctrl+F` 오늘 판, `Ctrl+Shift+F` 모든 날. |
| **자리 비움 가리기** | 5분 동안 입력이 없으면 판과 꺼낸 메모가 흐려집니다. |
| **AI 정리 (선택)** | 연결해 두면 아침마다 "번호는 고정으로", "끝난 줄 지우기" 같은 제안을 띄웁니다. 받은 것만 반영합니다. |

<table>
<tr>
<td width="50%"><img src="docs/assets/board-dark.png" alt="다크 모드"></td>
<td width="50%"><img src="docs/assets/board-edit.png" alt="편집 중 / 메뉴"></td>
</tr>
<tr>
<td align="center">다크 모드</td>
<td align="center"><code>/</code>로 제목·목록·체크리스트·코드·표 넣기</td>
</tr>
</table>

## 설치

1. 위의 **설치 파일**을 받아 실행합니다. 관리자 권한 없이 내 사용자 폴더에 설치됩니다.
2. 판이 열립니다. 빈 곳을 더블클릭해서 첫 메모를 적어 보세요.
3. 창의 X를 누르면 꺼지지 않고 **트레이**로 들어갑니다. 트레이 아이콘을 누르면 다시 열립니다.

새 버전도 같은 방법으로 설치 파일을 실행하면 됩니다. 메모는 그대로 남습니다.

**필요한 것:** Windows 10/11 x64, Microsoft Edge WebView2 런타임(Windows 11에는 기본으로 들어 있습니다).

## 단축키

| 키 | 하는 일 |
|---|---|
| 빈 곳 더블클릭 · `Ctrl+N` | 새 메모 |
| `Ctrl+Shift+N` | 체크박스로 시작하는 할 일 메모 (줄 첫머리에 `[] `를 쳐도 됩니다) |
| `Enter` · `F2` | 고른 메모 편집 |
| `Esc` | 편집·검색 끝내기, 선택 풀기 |
| `Delete` · `Backspace` | 고른 메모 지우기 |
| `Ctrl+Z` · `Ctrl+Y` | 되돌리기 · 다시 하기 |
| `Ctrl+A` · `Shift`+빈 곳 끌기 | 모두 고르기 · 상자로 고르기 |
| `Ctrl+D` | 복제 |
| 방향키 (`Shift`와 함께면 크게) | 고른 메모 옮기기 |
| `1`~`8` | 고른 메모 색 바꾸기 |
| `Ctrl+0` · `Ctrl+=` · `Ctrl+-` | 홈(오늘 메모 전체 보기) · 확대 · 축소 |
| `Ctrl+F` · `Ctrl+Shift+F` | 오늘 판 검색 · 모든 날 검색 |
| `Alt`를 누른 채 끌기 | 자석 없이 자유롭게 놓기 |

마우스로는: 메모 오른쪽 아래 손잡이로 크기 조절(두 번 누르면 글에 맞는 높이), 달력·시간표 안쪽 가장자리로 패널 너비 조절, 시간표 위에서 `Ctrl`+휠로 칸 높이 조절.

## 데이터는 어디에

모든 메모는 `%USERPROFILE%\DeskBoard`에 일반 파일로 저장됩니다. 위치는 설정에서 바꿀 수 있습니다.

```
DeskBoard\
  days\2026-12-15\
    board.json         메모 위치·색·크기
    memos\<id>.md       메모 내용 (그대로 읽을 수 있는 Markdown)
    timetable.json     그날 시간표
  백업\2026-12-15.zip  하루 넘기기마다 자동 백업 (14일치)
```

이미지는 백업 압축에 넣지 않고 날짜 폴더에 그대로 둡니다. 복원은 설정 → 백업에서 날짜를 고릅니다.

## AI 연결 (선택)

AI 없이도 모든 기능을 쓸 수 있습니다. 설정 → AI에서 하나를 고르고 **연결 확인**을 통과하면 켜집니다.

| 방식 | 준비 |
|---|---|
| API 연결 | OpenAI 호환 주소, 모델 이름, (필요하면) 키. 사내 vLLM 같은 서버도 됩니다. 키는 Windows 자격 증명 관리자에만 저장됩니다. |
| Codex 앱 · Claude 앱 | PC에 설치되어 로그인된 데스크톱 앱의 명령줄을 그대로 씁니다. 따로 로그인하지 않습니다. |
| Gemini CLI | 설치되어 로그인된 `gemini` 명령. |

AI로 보내는 것은 **어제 판의 글 메모**뿐입니다. 고정 메모, 꺼낸 메모, 이미지, 메모 메뉴에서 "AI에 보내지 않기"를 건 메모는 보내지 않습니다. AI 말고는 네트워크를 쓰지 않습니다(링크 미리보기도 하지 않습니다).

## 직접 빌드하기

```powershell
npm ci
npm test
cd src-tauri; cargo test; cd ..
npx tauri build          # src-tauri\target\release\bundle\nsis\ 에 설치 파일
```

Node 24, Rust 1.95 이상, Visual Studio Build Tools(C++)가 필요합니다.

## 만든 재료

[Tauri 2](https://tauri.app), [React](https://react.dev), [BlockNote](https://www.blocknotejs.org) (MPL-2.0), [Lucide](https://lucide.dev) 아이콘, [Pretendard](https://github.com/orioncactus/pretendard) 글꼴. 각 라이선스 전문은 설치 폴더의 `licenses\`에 있습니다.
