import { useEffect } from "react";
import { listenForBackButton } from "./backButton";
import { backrow } from "./desktop";
import { BrowsePage } from "./BrowsePage";
import { DownloadsPage } from "./DownloadsPage";
import { HomePage } from "./HomePage";
import { RoomPage } from "./RoomPage";
import { SessionPage } from "./SessionPage";
import { WebsitePage } from "./WebsitePage";

// Routes: /r/CODE is a room, /s/CODE a party saved on this PC, /downloads lists the app's
// downloads, /browse is for finding a movie or show, anything else is home. In a normal browser this is the website, which offers the app instead.
export function App() {
  // Invite links opened while the app runs come in here.
  useEffect(() => backrow?.onOpenPath((path) => location.assign(path)), []);
  // The back button goes home from any screen that doesn't say otherwise (a room asks first).
  useEffect(() => listenForBackButton(() => location.pathname !== "/" && location.assign("/")), []);

  const match = /^\/r\/([A-Z0-9]{6})\/?$/.exec(location.pathname);
  const room = match?.[1] ? { code: match[1], token: new URLSearchParams(location.hash.slice(1)).get("t") } : null;
  if (!backrow) return <WebsitePage room={room} />;
  if (room) return <RoomPage code={room.code} tokenFromLink={room.token} />;
  const saved = /^\/s\/([A-Z0-9]{6})$/.exec(location.pathname)?.[1];
  if (saved) return <SessionPage code={saved} />;
  if (location.pathname === "/downloads") return <DownloadsPage />;
  if (location.pathname === "/browse") return <BrowsePage />;
  return <HomePage />;
}
