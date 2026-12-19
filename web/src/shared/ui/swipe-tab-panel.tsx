import { useLayoutEffect, useRef, type ReactNode, type TouchEvent } from "react";

import "./swipe-tab-panel.css";

const swipeMinDistance = 48;
const swipeMaxDuration = 700;
const directionThreshold = 12;
const horizontalBias = 1.35;
const browserEdgeWidth = 28;

const interactiveSurface =
  'a, button, input, textarea, select, option, label, summary, [contenteditable]:not([contenteditable="false"]), [role="button"], [role="slider"], [role="switch"], [role="tab"], [role="dialog"], [role="alertdialog"], [draggable="true"], dialog';

type Gesture = {
  id: number;
  x: number;
  y: number;
  startedAt: number;
  horizontal: boolean;
};

function canStart(target: EventTarget, panel: HTMLElement) {
  if (
    !(target instanceof Element) ||
    !panel.contains(target) ||
    target.closest(interactiveSurface)
  ) {
    return false;
  }

  for (
    let element: Element | null = target;
    element && panel.contains(element);
    element = element.parentElement
  ) {
    if (
      element.scrollWidth > element.clientWidth + 1 &&
      /^(auto|scroll)$/.test(getComputedStyle(element).overflowX)
    ) {
      return false;
    }
  }
  return true;
}

export function SwipeTabPanel<Panel extends string>({
  tabs,
  activeTab,
  onTabChange,
  enabled = true,
  children,
}: {
  tabs: readonly Panel[];
  activeTab: Panel;
  onTabChange: (tab: Panel) => void;
  enabled?: boolean;
  children: ReactNode;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const gesture = useRef<Gesture | null>(null);
  const activeIndex = tabs.indexOf(activeTab);
  const previousIndex = useRef(activeIndex);

  useLayoutEffect(() => {
    const previous = previousIndex.current;
    previousIndex.current = activeIndex;
    gesture.current = null;
    const element = panel.current;
    if (
      !enabled ||
      !element ||
      previous < 0 ||
      previous === activeIndex ||
      !window.matchMedia("(any-pointer: coarse)").matches ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    ) {
      return;
    }
    const offset = activeIndex > previous ? 8 : -8;
    const animation = element.animate(
      [
        { opacity: 0.75, transform: `translateX(${offset}px)` },
        { opacity: 1, transform: "translateX(0)" },
      ],
      { duration: 170, easing: "cubic-bezier(0.2, 0.75, 0.3, 1)" },
    );
    return () => animation.cancel();
  }, [activeIndex, enabled]);

  // ブラウザの縦スクロールや画面端の操作を妨げないよう、タッチイベントの既定動作は止めない。
  const handleStart = (event: TouchEvent<HTMLDivElement>) => {
    gesture.current = null;
    const touch = event.touches.length === 1 ? event.touches.item(0) : null;
    if (
      !enabled ||
      activeIndex < 0 ||
      !touch ||
      touch.clientX < browserEdgeWidth ||
      touch.clientX > (window.visualViewport?.width ?? window.innerWidth) - browserEdgeWidth ||
      (window.visualViewport?.scale ?? 1) > 1 ||
      !canStart(event.target, event.currentTarget)
    ) {
      return;
    }
    gesture.current = {
      id: touch.identifier,
      x: touch.clientX,
      y: touch.clientY,
      startedAt: event.timeStamp,
      horizontal: false,
    };
  };

  const handleMove = (event: TouchEvent<HTMLDivElement>) => {
    const start = gesture.current;
    if (!start) return;
    const touch = event.touches.length === 1 ? event.touches.item(0) : null;
    if (!touch || touch.identifier !== start.id) {
      gesture.current = null;
      return;
    }
    if (start.horizontal) return;
    const x = Math.abs(touch.clientX - start.x);
    const y = Math.abs(touch.clientY - start.y);
    if (y >= directionThreshold && y >= x) {
      gesture.current = null;
    } else if (x >= directionThreshold && x >= y * horizontalBias) {
      start.horizontal = true;
    }
  };

  const handleEnd = (event: TouchEvent<HTMLDivElement>) => {
    const start = gesture.current;
    gesture.current = null;
    if (
      !enabled ||
      !start?.horizontal ||
      event.touches.length !== 0 ||
      event.timeStamp - start.startedAt > swipeMaxDuration
    ) {
      return;
    }
    const touch = event.changedTouches.item(0);
    if (!touch || touch.identifier !== start.id) return;
    const x = touch.clientX - start.x;
    const y = touch.clientY - start.y;
    if (Math.abs(x) < swipeMinDistance || Math.abs(x) < Math.abs(y) * horizontalBias) return;

    const selection = window.getSelection();
    if (
      selection?.anchorNode &&
      !selection.isCollapsed &&
      event.currentTarget.contains(selection.anchorNode)
    ) {
      return;
    }
    const nextTab = tabs[activeIndex + (x < 0 ? 1 : -1)];
    if (nextTab !== undefined) onTabChange(nextTab);
  };

  return (
    <div
      className="swipe-tab-panel"
      ref={panel}
      onTouchStart={handleStart}
      onTouchMove={handleMove}
      onTouchEnd={handleEnd}
      onTouchCancel={() => {
        gesture.current = null;
      }}
    >
      {children}
    </div>
  );
}
