"use client";

/// The club's own Stripe key: the default way a club takes cards.
/// See docs/CLUB_OWN_STRIPE_KEY_PLAN.md §7.
///
/// The secretary pastes a restricted key (rk_…) and confirms it is them with
/// their password (or a code, if they sign in without one). The key goes
/// straight to the server and is never kept here: not in state after saving,
/// not in storage, and the field is a password field so it isn't shown or
/// remembered by the browser. The server only ever sends back its last four.

import { useState } from "react";
import { api, readErr } from "@/lib/api";
import { useT } from "@/lib/i18n/provider";

export type OwnKey = {
  available: boolean;
  state: "not_set" | "ok" | "invalid";
  account_name: string | null;
  key_hint: string | null;
  verified_at: string | null;
  takes: string;
};

function errCode(err: unknown): string | undefined {
  try {
    return JSON.parse((err as Error).message).code;
  } catch {
    return undefined;
  }
}

export default function OwnKeyPanel({
  clubId,
  ownKey,
  canManage,
  onChanged,
}: {
  clubId: string;
  ownKey: OwnKey;
  canManage: boolean;
  onChanged: () => void;
}) {
  const t = useT();
  const [editing, setEditing] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [key, setKey] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  // People who sign in with Google, Apple or WhatsApp have no password.
  const [useCode, setUseCode] = useState(false);
  const [codeSentTo, setCodeSentTo] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const reset = () => {
    setEditing(false);
    setRemoving(false);
    setKey("");
    setPassword("");
    setCode("");
    setError(null);
  };

  const stepUp = async (): Promise<string> => {
    const out = await api<{ step_up_token: string }>(
      "POST",
      "/auth/step-up",
      useCode ? { code: code.trim() } : { password }
    );
    return out.step_up_token;
  };

  const sendCode = async () => {
    setBusy(true);
    setError(null);
    try {
      const out = await api<{ sent_to: string }>("POST", "/auth/step-up/code", {});
      setCodeSentTo(out.sent_to);
    } catch (err) {
      setError(readErr(err, t("ownkey.could_not_send_code")));
    } finally {
      setBusy(false);
    }
  };

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const token = await stepUp();
      if (removing) {
        await api("DELETE", `/clubs/${clubId}/stripe/key`, undefined, true, false, undefined, {
          "X-Step-Up": token,
        });
      } else {
        await api("PUT", `/clubs/${clubId}/stripe/key`, { restricted_key: key }, true, false, undefined, {
          "X-Step-Up": token,
        });
      }
      reset();
      onChanged();
    } catch (err) {
      const c = errCode(err);
      if (c === "no_password") {
        setUseCode(true);
        setError(t("ownkey.no_password"));
      } else {
        setError(readErr(err, t("ownkey.could_not_save")));
      }
    } finally {
      // Never keep the key around once it has been sent.
      setKey("");
      setBusy(false);
    }
  };

  const line =
    ownKey.state === "ok"
      ? ownKey.account_name
        ? t("ownkey.in_use_named", { name: ownKey.account_name })
        : t("ownkey.in_use")
      : ownKey.state === "invalid"
        ? t("ownkey.invalid")
        : t("ownkey.not_set");
  const tone = ownKey.state === "ok" ? "tag" : ownKey.state === "invalid" ? "tag gold" : "tag grey";

  return (
    <section className="panel" data-testid="own-key-panel">
      <h2>{t("ownkey.title")}</h2>
      <p>
        <span className={tone} data-state={ownKey.state}>{line}</span>
      </p>
      {canManage && ownKey.key_hint && (
        <p className="subtle">
          {t("ownkey.key_hint", { hint: ownKey.key_hint })}
        </p>
      )}
      {!ownKey.available && <p className="subtle">{t("ownkey.unavailable")}</p>}
      {!canManage && <p className="subtle">{t("ownkey.secretary_only")}</p>}

      {canManage && ownKey.available && !editing && !removing && (
        <div className="field-row" style={{ marginTop: "var(--s4)" }}>
          <button className="btn primary" type="button" onClick={() => setEditing(true)}>
            {ownKey.state === "not_set" ? t("ownkey.add") : t("ownkey.replace")}
          </button>
          {ownKey.state !== "not_set" && (
            <button className="btn ghost sm" type="button" onClick={() => setRemoving(true)}>
              {t("ownkey.remove")}
            </button>
          )}
        </div>
      )}

      {canManage && ownKey.available && (editing || removing) && (
        <form onSubmit={submit} style={{ marginTop: "var(--s4)" }} autoComplete="off">
          {editing && (
            <>
              <label className="field">
                <span>{t("ownkey.key_label", { prefix: ownKey.takes })}</span>
                <input
                  type="password"
                  name="club-stripe-restricted-key"
                  autoComplete="off"
                  spellCheck={false}
                  required
                  placeholder={`${ownKey.takes}…`}
                  value={key}
                  onChange={(e) => setKey(e.target.value)}
                  data-testid="own-key-input"
                />
              </label>
              <details className="subtle" style={{ marginBottom: "var(--s3)" }}>
                <summary>{t("ownkey.how_to_make")}</summary>
                <ol>
                  <li>{t("ownkey.step_open")}</li>
                  <li>{t("ownkey.step_perms")}</li>
                  <li>{t("ownkey.step_none")}</li>
                  <li>{t("ownkey.step_paste")}</li>
                </ol>
              </details>
            </>
          )}
          {removing && <p>{t("ownkey.remove_confirm")}</p>}

          {useCode ? (
            <>
              <div className="field-row">
                <button className="btn sm" type="button" disabled={busy} onClick={sendCode}>
                  {codeSentTo ? t("ownkey.send_again") : t("ownkey.send_code")}
                </button>
                {codeSentTo && <span className="subtle">{t("ownkey.code_sent", { to: codeSentTo })}</span>}
              </div>
              <label className="field">
                <span>{t("ownkey.code_label")}</span>
                <input
                  inputMode="numeric"
                  autoComplete="one-time-code"
                  maxLength={6}
                  required
                  value={code}
                  onChange={(e) => setCode(e.target.value)}
                />
              </label>
            </>
          ) : (
            <label className="field">
              <span>{t("ownkey.password_label")}</span>
              <input
                type="password"
                autoComplete="current-password"
                required
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                data-testid="own-key-password"
              />
            </label>
          )}

          {error && <p className="error" role="alert">{error}</p>}
          <div className="field-row">
            <button className={removing ? "btn danger" : "btn primary"} type="submit" disabled={busy}>
              {busy ? t("ownkey.checking") : removing ? t("ownkey.remove") : t("ownkey.save")}
            </button>
            <button className="btn" type="button" disabled={busy} onClick={reset}>
              {t("ownkey.cancel")}
            </button>
          </div>
        </form>
      )}
    </section>
  );
}
