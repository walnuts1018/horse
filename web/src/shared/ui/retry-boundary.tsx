import { Component, Fragment, type ReactNode } from "react";

type Props = {
  children: ReactNode | ((attempt: number) => ReactNode);
  className: string;
  message: string;
  resetKey?: string;
};

type State = {
  failed: boolean;
  attempt: number;
  resetKey?: string;
};

export class RetryBoundary extends Component<Props, State> {
  state: State = { failed: false, attempt: 0, resetKey: this.props.resetKey };

  static getDerivedStateFromError(): Pick<State, "failed"> {
    return { failed: true };
  }

  static getDerivedStateFromProps({ resetKey }: Props, state: State): Partial<State> | null {
    if (state.resetKey === resetKey) return null;
    // 条件が変わったときは前のエラーを解除し、取得済みの子コンポーネントは維持する。
    return { failed: false, resetKey };
  }

  render() {
    if (this.state.failed) {
      return (
        <section className={this.props.className} role="alert">
          <p>{this.props.message}</p>
          <button
            className="button button-soft"
            type="button"
            onClick={() =>
              this.setState((state) => ({ failed: false, attempt: state.attempt + 1 }))
            }
          >
            再試行
          </button>
        </section>
      );
    }
    const { children } = this.props;
    return (
      <Fragment key={this.state.attempt}>
        {typeof children === "function" ? children(this.state.attempt) : children}
      </Fragment>
    );
  }
}
