import { Component, Fragment, type ReactNode } from "react";

/** 이 안에 또 오류가 나면 되풀이하지 않고 멈춘다. */
const SOON = 5000;

/**
 * 화면을 그리다 오류가 나도 창이 하얗게 남지 않게 한다. 한 번은 처음부터 다시 그린다.
 * 쓰던 글은 편집기가 사라지며 저장하고, 다시 그릴 때 아직 저장 중인 글도 덮어 보인다(load.ts).
 */
export class Safe extends Component<{ children: ReactNode }, { turn: number; at: number; stuck: boolean }> {
  state = { turn: 0, at: -SOON, stuck: false };
  // getDerivedStateFromError는 쓰지 않는다. 같은 그리기 안에서 바로 다시 그려, 또 오류가 나면 밖으로 새어 나간다.
  componentDidCatch(error: unknown) {
    console.error(error);
    const now = performance.now();
    this.setState((s) => ({ turn: s.turn + 1, at: now, stuck: now - s.at < SOON }));
  }
  render() {
    if (this.state.stuck)
      return (
        <div role="alert" onClick={() => location.reload()}>
          화면을 표시하지 못했어요 · 누르면 다시 열어요
        </div>
      );
    return <Fragment key={this.state.turn}>{this.props.children}</Fragment>;
  }
}
