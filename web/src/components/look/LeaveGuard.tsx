"use client";

import { useEffect } from "react";
import { useT } from "@/lib/i18n/provider";

/// Asks before the scorer leaves: a link, the back swipe, or closing the page.
/// Nothing would be lost (every ball is already on the device), but a stray
/// thumb on the boundary should not cost the next ball.
export function LeaveGuard() {
  const t = useT();
  useEffect(() => {
    let leaving = false;
    const ask = () => (leaving = window.confirm(t("eng.leave_scoring")));

    const onClick = (e: MouseEvent) => {
      if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      const link = (e.target as Element | null)?.closest?.("a[href]") as HTMLAnchorElement | null;
      if (!link || link.target === "_blank" || link.hasAttribute("download")) return;
      const to = new URL(link.href, window.location.href);
      if (!/^https?:$/.test(to.protocol) || to.pathname === window.location.pathname) return;
      if (!ask()) {
        e.preventDefault();
        e.stopPropagation();
      }
    };
    const onUnload = (e: BeforeUnloadEvent) => {
      if (!leaving) e.preventDefault();
    };
    // One spare entry for this same page, so the first back swipe lands here
    // and can be asked about rather than already being somewhere else.
    const here = window.location.href;
    const arm = () => window.history.pushState(window.history.state, "", here);
    const onBack = () => {
      if (leaving) return;
      if (ask()) window.history.back();
      else arm();
    };
    arm();
    document.addEventListener("click", onClick, true);
    window.addEventListener("beforeunload", onUnload);
    window.addEventListener("popstate", onBack);
    return () => {
      document.removeEventListener("click", onClick, true);
      window.removeEventListener("beforeunload", onUnload);
      window.removeEventListener("popstate", onBack);
    };
  }, [t]);
  return null;
}
