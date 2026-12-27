# BackRow privacy policy

BackRow has no accounts, no analytics and no ads. It sends nothing about you anywhere except
what it needs to do what you ask. This is everything it talks to:

- **The BackRow room server** (`backrow.abadyapps.workers.dev`, run on Cloudflare Workers).
  When you start or join a party it receives the display name you type, your chat messages,
  playback actions (play, pause, seek), download progress you share with the room, and subtitles
  you choose to share. A room is deleted 7 days after the last person leaves it. Like any
  web server, Cloudflare sees your IP address. [Cloudflare's privacy policy](https://www.cloudflare.com/privacypolicy/)
- **Other people sharing the same torrent.** When a party plays a torrent, your copy of BackRow
  downloads and shares it with other BitTorrent peers and trackers, who see your IP address and
  which torrent you are sharing. Upload is capped and stops when the party ends.
- **Subtitle search**, only when you open the subtitle menu or download subtitles. Stremio's
  OpenSubtitles addon and [OpenSubtitles](https://www.opensubtitles.com/en/privacy) see your IP
  address, which movie or episode it is, and the file's size and fingerprint. If the movie wasn't
  picked while browsing, its title is first looked up with Cinemeta (see Addons).
- **[TheIntroDB](https://theintrodb.org)**, when you play a movie or episode you picked while browsing,
  to find where its opening and credits are. It sees your IP address, which movie or episode it is and
  how long your copy is. Turn it off with "Skip buttons" in Settings.
- **Addons**, only when you browse movies and shows. The server of each addon you have turned on
  sees your IP address and which lists, titles and searches you open. The servers that host its
  posters see your IP address and which pictures load. Cinemeta, run by
  [Stremio](https://www.stremio.com/), comes with BackRow, and you can turn it off. Any others are
  ones you added. When you press Play, the ones that supply video see which movie or episode it is.
- **Video servers**, when the movie is a direct link from an addon or one the host pasted: the server
  that has the file sees the IP address of everyone in the party.
- **GitHub**, once when the app starts, to check for a newer version of BackRow.
  [GitHub's privacy statement](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement)

Everything else stays on your PC: downloaded movies in your movies folder (`Videos\BackRow` unless
you pick another), and your settings, the parties you've joined, subtitles, your addons and what
they last answered in `%LOCALAPPDATA%\BackRow`. Downloads you don't keep are deleted when you choose
Delete, or 7 days after the party. Uninstalling BackRow from Windows Settings removes the app.

Questions: open an issue at https://github.com/omarabady1/backrow/issues.
