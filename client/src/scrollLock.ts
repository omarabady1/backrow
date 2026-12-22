import { useLayoutEffect } from "react";

let locks = 0;

/**
 * While this component is shown, the page behind it stays where it is: the wheel over a dialog
 * would otherwise carry on into the page once the dialog has no further to go.
 */
export function useScrollLock(): void {
  useLayoutEffect(() => {
    const { documentElement: page, body } = document;
    if (locks++ === 0) {
      // The scrollbar's width stays free, so nothing behind moves sideways and wraps differently.
      body.style.paddingRight = `${window.innerWidth - page.clientWidth}px`;
      page.style.overflow = "hidden";
    }
    return () => {
      if (--locks > 0) return;
      page.style.overflow = "";
      body.style.paddingRight = "";
    };
  }, []);
}
