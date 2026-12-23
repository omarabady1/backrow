import { Suspense, lazy, useEffect } from "react";
import { listenForBackButton } from "./backButton";
import { backrow } from "./desktop";
import { BrowsePage } from "./BrowsePage";
import { RoomPage } from "./RoomPage";
import { SessionPage } from "./SessionPage";

// Loaded only in a normal browser, so the website's styles and fonts stay out of the app's window.
const WebsitePage = lazy(() => import("./WebsitePage").then((page) => ({ default: page.WebsitePage })));

// Routes: /r/CODE is a room, /s/CODE a party saved on this PC, anything else is browsing, with
// downloads and settings in it. In a normal browser this is the website, which offers the app instead.
export function App() {
  // Invite links opened while the app runs come in here.
  useEffect(() => backrow?.onOpenPath((path) => location.assign(path)), []);
  // The back button goes to browsing from any screen that doesn't say otherwise (a room asks first).
  useEffect(() => listenForBackButton(() => location.pathname !== "/" && location.assign("/")), []);

  const match = /^\/r\/([A-Z0-9]{6})\/?$/.exec(location.pathname);
  const room = match?.[1] ? { code: match[1], token: new URLSearchParams(location.hash.slice(1)).get("t") } : null;
  if (!backrow) {
    return (
      <Suspense>
        <WebsitePage room={room} />
      </Suspense>
    );
  }
  if (room) return <RoomPage code={room.code} tokenFromLink={room.token} />;
  const saved = /^\/s\/([A-Z0-9]{6})$/.exec(location.pathname)?.[1];
  if (saved) return <SessionPage code={saved} />;
  return <BrowsePage />;
}
