import { useEffect, useRef, useState, type FormEvent } from "react";
import { imageUrl, type AddonInfo } from "@backrow/shared";
import { useBackButton } from "./backButton";
import { api } from "./desktop";
import { useScrollLock } from "./scrollLock";
import { message } from "./subtitles";
import { Icon } from "./ui";

/** The installed addons: turn them on or off, remove them, or add one by its link. */
export function AddonsSheet({ onChange, onClose }: { onChange: () => void; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [addons, setAddons] = useState<AddonInfo[] | null>(null);
  const [link, setLink] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => dialog.current?.showModal(), []);
  useBackButton(onClose);
  useScrollLock();
  useEffect(() => {
    api()
      .addons()
      .then(setAddons, (e: unknown) => setError(message(e)));
  }, []);

  const change = async (work: Promise<AddonInfo[]>): Promise<boolean> => {
    setBusy(true);
    setError(null);
    try {
      setAddons(await work);
      onChange();
      return true;
    } catch (e) {
      setError(message(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  const add = async (event: FormEvent) => {
    event.preventDefault();
    if (await change(api().addAddon(link))) setLink("");
  };

  return (
    <dialog ref={dialog} className="sheet addons-sheet" aria-labelledby="addons-title" onClose={onClose}>
      <button className="icon-btn sheet-close" aria-label="Close" onClick={onClose}>
        {Icon.close}
      </button>
      <section>
        <h2 id="addons-title">Addons</h2>
        <p className="lede">
          Addons supply the lists, search and movie details you browse, and some supply video. Each one's server sees your IP
          address and what you look up there. Only add ones you trust, and only watch what you have the rights to.
        </p>
        <form onSubmit={(e) => void add(e)}>
          <div className="field">
            <label htmlFor="addon-link">Add one by its link</label>
            <div className="joined">
              <input
                id="addon-link"
                className="input"
                value={link}
                placeholder="https://…/manifest.json"
                spellCheck={false}
                onChange={(e) => setLink(e.target.value)}
              />
              <button type="submit" className="btn btn-out" disabled={busy || !link.trim()}>
                {busy && link.trim() ? "Checking…" : "Add"}
              </button>
            </div>
            <p className="hint">For AIOMetadata, finish its setup page first, then paste the link it gives you.</p>
          </div>
        </form>
        {error && (
          <p className="alert" role="alert">
            {error}
          </p>
        )}
      </section>
      <section>
        <ul className="addon-list">
          {addons?.map((addon) => (
            <li key={addon.id}>
              <AddonLogo addon={addon} />
              <div className="addon-text">
                <b>{addon.name}</b>
                <small>{addon.builtIn ? "Comes with BackRow" : addon.host}</small>
                {addon.description && <p>{addon.description}</p>}
                {addon.problem && <p className="alert">{addon.problem}</p>}
                {addon.hasStreams && <p>Supplies video sources.</p>}
              </div>
              {!addon.builtIn && (
                <button
                  className="btn btn-text"
                  disabled={busy}
                  aria-label={`Remove ${addon.name}`}
                  onClick={() => void change(api().removeAddon(addon.id))}
                >
                  Remove
                </button>
              )}
              <span className="switch">
                <input
                  type="checkbox"
                  role="switch"
                  aria-label={`Use ${addon.name}`}
                  checked={addon.enabled}
                  disabled={busy}
                  onChange={(e) => void change(api().setAddonEnabled(addon.id, e.target.checked))}
                />
                <span />
              </span>
            </li>
          ))}
        </ul>
      </section>
    </dialog>
  );
}

function AddonLogo({ addon }: { addon: AddonInfo }) {
  const [failed, setFailed] = useState(false);
  return (
    <span className="addon-logo" aria-hidden="true">
      {addon.logo && !failed ? <img src={imageUrl(addon.logo)} alt="" onError={() => setFailed(true)} /> : addon.name.charAt(0)}
    </span>
  );
}
