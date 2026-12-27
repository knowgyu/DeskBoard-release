import { X } from "lucide-react";

type Row = [string, string];
/** Ctrl+/ 로 여닫는 단축키 안내. */
export function Shortcuts({ drag, close }: { drag: "pan" | "select"; close: () => void }) {
  const groups: [string, Row[]][] = [
    [
      "보드",
      [
        ["빈 곳 더블클릭 · Ctrl+N", "새 메모"],
        ["Ctrl+Shift+N", "할 일 메모"],
        ["Ctrl+V", "글·이미지·링크 붙여넣기"],
        drag === "select" ? ["빈 곳 드래그", "여러 개 선택"] : ["빈 곳 드래그", "보드 이동"],
        drag === "select" ? ["Space+드래그 · 가운데 버튼", "보드 이동"] : ["Ctrl+빈 곳 드래그", "여러 개 선택"],
        ["휠 · Ctrl+휠", "보드 이동 · 확대/축소"],
        ["Ctrl+0", "오늘 메모 모두 보기"],
        ["Ctrl+= · Ctrl+-", "확대 · 축소"],
      ],
    ],
    [
      "메모",
      [
        ["Enter · F2", "편집 시작"],
        ["Esc", "편집 끝내기 · 선택 풀기"],
        ["방향키 (Shift)", "조금 (크게) 이동"],
        ["Ctrl+A · Ctrl+D", "모두 선택 · 복제"],
        ["Ctrl+C", "복사 (이미지가 든 메모는 이미지로)"],
        ["Ctrl+G · Ctrl+Shift+G", "선택한 메모 묶기 · 묶음 풀기"],
        ["1 ~ 8", "색 바꾸기"],
        ["Delete", "삭제"],
        ["Ctrl+Z · Ctrl+Y", "되돌리기 · 다시 하기"],
        ["Alt+드래그 · Shift+드래그", "자석 끄기 · 가로나 세로로만 이동"],
        ["Ctrl+클릭 · Shift+클릭", "선택 추가·해제"],
      ],
    ],
    [
      "편집",
      [
        ["/", "제목·목록·체크리스트·코드·표"],
        ["``` Enter", "코드 블록"],
        ["↑ · ↓ (코드 블록 끝)", "코드 블록 밖에 새 줄"],
        ["[] 띄어쓰기", "체크박스"],
        ["Ctrl+B · Ctrl+I", "굵게 · 기울임"],
      ],
    ],
    [
      "찾기 · 시간표",
      [
        ["Ctrl+F", "오늘 보드에서 찾기"],
        ["Ctrl+Shift+F", "모든 날에서 찾기"],
        ["빈 칸 드래그 · 더블클릭", "일정 만들기"],
        ["Ctrl+휠 (시간표 위)", "칸 높이 조절"],
        ["Ctrl+/", "단축키 안내 열기·닫기"],
      ],
    ],
  ];
  return (
    <div className="shortcuts-back" onPointerDown={close}>
      <section
        className="panel shortcuts ui-body"
        role="dialog"
        aria-label="단축키"
        onPointerDown={(e) => e.stopPropagation()}
      >
        <div className="row head">
          <b className="ui-title">단축키</b>
          <button aria-label="닫기" onClick={close}>
            <X />
          </button>
        </div>
        <div className="grid">
          {groups.map(([title, rows]) => (
            <div key={title}>
              <h3 className="ui-label">{title}</h3>
              <dl>
                {rows.map(([k, d]) => (
                  <div key={k}>
                    <dt>
                      {k.split(" · ").map((part, i) => (
                        <kbd key={i}>{part}</kbd>
                      ))}
                    </dt>
                    <dd>{d}</dd>
                  </div>
                ))}
              </dl>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
