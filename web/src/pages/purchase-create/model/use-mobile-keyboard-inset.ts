import { useEffect, type RefObject } from "react";

/**
 * ソフトウェアキーボードの表示中かどうかを、対象要素のdata-keyboard-open属性へ反映する。
 * visualViewportの高さはブラウザUIの伸縮でも変わるため、入力中の要素と表示領域の重なり量から判定する。
 */
export function useMobileKeyboardInset(ref: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const viewport = window.visualViewport;
    if (!viewport) return;
    let frame = 0;
    let clearViewportHeight = viewport.height;
    const updateKeyboardInset = () => {
      window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        const target = ref.current;
        const active = document.activeElement;
        if (!target) return;
        const editing =
          active instanceof HTMLElement &&
          target.contains(active) &&
          active.matches(
            'textarea, [contenteditable="true"], input:not([type]), input:is([type="text"], [type="search"], [type="tel"], [type="email"], [type="url"], [type="number"])',
          );
        if (!editing) clearViewportHeight = viewport.height;
        const overlap = Math.max(
          clearViewportHeight - viewport.height,
          window.innerHeight - viewport.height - viewport.offsetTop,
        );
        const keyboardOpen =
          editing &&
          window.matchMedia("(max-width: 760px)").matches &&
          Math.abs(viewport.scale - 1) < 0.01 &&
          overlap >= 80;
        target.toggleAttribute("data-keyboard-open", keyboardOpen);
      });
    };
    updateKeyboardInset();
    viewport.addEventListener("resize", updateKeyboardInset);
    viewport.addEventListener("scroll", updateKeyboardInset);
    window.addEventListener("resize", updateKeyboardInset);
    document.addEventListener("focusin", updateKeyboardInset);
    document.addEventListener("focusout", updateKeyboardInset);
    return () => {
      window.cancelAnimationFrame(frame);
      viewport.removeEventListener("resize", updateKeyboardInset);
      viewport.removeEventListener("scroll", updateKeyboardInset);
      window.removeEventListener("resize", updateKeyboardInset);
      document.removeEventListener("focusin", updateKeyboardInset);
      document.removeEventListener("focusout", updateKeyboardInset);
    };
  }, [ref]);
}
