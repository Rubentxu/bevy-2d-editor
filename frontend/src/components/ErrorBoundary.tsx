import { Component } from "react";
import type { ReactNode } from "react";

export interface ErrorBoundaryProps {
  children: ReactNode;
  /** What failed to load, for the fallback message (e.g. "el editor de código"). */
  label?: string;
  /**
   * When any key changes, a caught error is cleared and the children
   * re-render. Pair with `onReset` when the parent recreates a
   * `React.lazy` component: a rejected lazy module stays rejected on
   * remount, so the retry must hand back a fresh lazy component (new
   * factory call), not just a remount of the same lazy component.
   */
  resetKeys?: readonly unknown[];
  /** Called when the retry button is clicked, before the reset. */
  onReset?: () => void;
}

interface ErrorBoundaryState {
  error: Error | null;
}

/**
 * TASK-170: recoverable error surface for a subtree (typically a
 * `React.lazy` chunk). A failed chunk load (e.g. Vite answering 504
 * while it re-optimizes deps) otherwise propagates to the root and
 * unmounts the whole editor. Catching it here keeps the shell
 * (menubar, other modes) mounted and offers a retry that re-attempts
 * the lazy load. There was no prior ErrorBoundary or lazy-reset
 * pattern in this codebase; the fallback mirrors the AppShell
 * engine-init error (red message + "Reintentar" button).
 */
export default class ErrorBoundary extends Component<
  ErrorBoundaryProps,
  ErrorBoundaryState
> {
  constructor(props: ErrorBoundaryProps) {
    super(props);
    this.state = { error: null };
  }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: { componentStack?: string | null }) {
    console.error(
      `ErrorBoundary (${this.props.label ?? "subtree"}):`,
      error,
      info?.componentStack ?? "",
    );
  }

  componentDidUpdate(prevProps: ErrorBoundaryProps) {
    if (this.state.error === null) return;
    const prevKeys = prevProps.resetKeys ?? [];
    const nextKeys = this.props.resetKeys ?? [];
    const changed =
      prevKeys.length !== nextKeys.length ||
      prevKeys.some((key, i) => !Object.is(key, nextKeys[i]));
    if (changed) {
      this.setState({ error: null });
    }
  }

  private handleRetry = () => {
    this.setState({ error: null });
    this.props.onReset?.();
  };

  render() {
    const { error } = this.state;
    if (error === null) {
      return this.props.children;
    }
    const label = this.props.label ?? "esta sección";
    return (
      <div style={{ padding: 16 }} data-testid="error-boundary" role="alert">
        <div style={{ color: "#c00" }} data-testid="error-boundary-message">
          No se pudo cargar {label}: {error.message}
        </div>
        <button
          data-testid="error-boundary-retry-btn"
          onClick={this.handleRetry}
          style={{ marginTop: 8 }}
        >
          Reintentar
        </button>
      </div>
    );
  }
}
