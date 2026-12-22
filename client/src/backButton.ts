import { useEffect, useRef } from "react";

// The mouse's back button (and Alt+Left, or a keyboard's Back key) means "step back" on the
// screen that's open: in a room it closes what's open and then asks before leaving; elsewhere it
// goes to browsing. Forward does nothing. The app keeps no browser history at all (see desktop main.ts),
// so the browser's own back and forward can never drop someone out of a room, or back into one.

type Handler = () => void;
/** The screens' handlers, innermost (most recently shown) last. */
const handlers: { current: Handler }[] = [];

/** While this component is shown, the back button calls onBack. */
export function useBackButton(onBack: Handler): void {
  const ref = useRef(onBack);
  useEffect(() => {
    ref.current = onBack;
  });
  useEffect(() => {
    handlers.push(ref);
    return () => {
      handlers.splice(handlers.indexOf(ref), 1);
    };
  }, []);
}

/** Starts listening, once, for the app's window. Screens without a handler of their own get fallback. */
export function listenForBackButton(fallback: Handler): () => void {
  const back = () => (handlers.at(-1)?.current ?? fallback)();
  // Mouse buttons 3 and 4 are back and forward. Cancelling them keeps the browser out of it.
  const onMouse = (e: MouseEvent) => {
    if (e.button !== 3 && e.button !== 4) return;
    e.preventDefault();
    if (e.type === "mouseup" && e.button === 3) back();
  };
  const onKey = (e: KeyboardEvent) => {
    const isBack = e.key === "BrowserBack" || (e.altKey && e.key === "ArrowLeft");
    const isForward = e.key === "BrowserForward" || (e.altKey && e.key === "ArrowRight");
    if (!isBack && !isForward) return;
    e.preventDefault();
    if (isBack && !e.repeat) back();
  };
  window.addEventListener("mousedown", onMouse);
  window.addEventListener("mouseup", onMouse);
  window.addEventListener("keydown", onKey);
  return () => {
    window.removeEventListener("mousedown", onMouse);
    window.removeEventListener("mouseup", onMouse);
    window.removeEventListener("keydown", onKey);
  };
}
