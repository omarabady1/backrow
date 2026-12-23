import { WebsitePage } from "./WebsitePage";

// /r/CODE#t=TOKEN is an invite link; anything else is the front page.
export function App() {
  const match = /^\/r\/([A-Z0-9]{6})\/?$/.exec(location.pathname);
  const room = match?.[1] ? { code: match[1], token: new URLSearchParams(location.hash.slice(1)).get("t") } : null;
  return <WebsitePage room={room} />;
}
