import { X } from "lucide-react";

type Row = [string, string];
/** Ctrl+/ 로 여닫는 단축키 안내. */
export function Shortcuts({ drag, close }: { drag: "pan" | "select"; close: () => void }) {
  const groups: [string, Row[]][] = [
    [
      "판",
      [
        ["빈 곳 더블클릭 · Ctrl+N", "새 메모"],
        ["Ctrl+Shift+N", "할 일 메모"],
        ["Ctrl+V", "글·이미지·링크 붙여넣기"],
        drag === "select" ? ["빈 곳 끌기", "여러 개 고르기"] : ["빈 곳 끌기", "판 움직이기"],
        drag === "select" ? ["Space+끌기 · 가운데 버튼", "판 움직이기"] : ["Ctrl+빈 곳 끌기", "여러 개 고르기"],
        ["휠 · Ctrl+휠", "판 이동 · 확대/축소"],
        ["Ctrl+0", "오늘 메모 모두 보기"],
        ["Ctrl+= · Ctrl+-", "확대 · 축소"],
      ],
    ],
    [
      "메모",
      [
        ["Enter · F2", "편집 시작"],
        ["Esc", "편집 끝내기 · 선택 풀기"],
        ["방향키 (Shift)", "조금 (크게) 옮기기"],
        ["Ctrl+A · Ctrl+D", "모두 고르기 · 복제"],
        ["Ctrl+C", "복사 (이미지가 든 메모는 이미지로)"],
        ["Ctrl+G · Ctrl+Shift+G", "고른 메모 묶기 · 묶음 풀기"],
        ["1 ~ 8", "색 바꾸기"],
        ["Delete", "지우기"],
        ["Ctrl+Z · Ctrl+Y", "되돌리기 · 다시 하기"],
        ["Alt+끌기 · Shift+끌기", "자석 없이 · 가로·세로로만 옮기기"],
        ["Ctrl+누르기 · Shift+누르기", "선택에 넣고 빼기"],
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
        ["Ctrl+F", "오늘 판에서 찾기"],
        ["Ctrl+Shift+F", "모든 날에서 찾기"],
        ["빈 칸 끌기 · 더블클릭", "일정 만들기"],
        ["Ctrl+휠 (시간표 위)", "칸 높이"],
        ["Ctrl+/", "이 안내 열고 닫기"],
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
