import { lazy, Suspense, useState } from "react";
import type { User } from "@noxxie/shared";
import { useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { openLegal } from "@/lib/legal";
import { auth } from "@/locales/auth";
import { settings } from "@/locales/settings";
import { terms } from "@/locales/terms";
import { Avatar, BrandMark } from "@/shared/ui";
import styles from "./TermsScreen.module.css";

// The settings are only needed by who gives up here.
const DeleteAccountDialog = lazy(() => import("@/features/settings/Settings").then(module => ({ default: module.DeleteAccountDialog })));

/** "… Termos de Serviço … Política de Privacidade", linked to the site. */
export function LegalLinks({ text }: { text: "notice" | "seeAlso" | "agree" }) {
  const t = useT(terms);
  return <>{t.rich(text, {
    terms: <button type="button" className="link-button" onClick={() => openLegal("terms", t.locale)}>{t("termsName")}</button>,
    privacy: <button type="button" className="link-button" onClick={() => openLegal("privacy", t.locale)}>{t("privacyName")}</button>,
  })}</>;
}

/** Shown after signing in until the account accepts the terms in force. */
export function TermsScreen({ user, version, onAccepted, onLogout, onAccountDeleted }: {
  user: User;
  /** The version in force, which the API records. */
  version: string;
  onAccepted: (user: User) => void;
  onLogout: () => Promise<void>;
  onAccountDeleted: () => void;
}) {
  const t = useT(terms);
  const ta = useT(auth);
  const ts = useT(settings);
  const [agreed, setAgreed] = useState(false);
  const [age, setAge] = useState(false);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [error, setError] = useState("");

  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try { await action(); }
    catch (cause) { setError(message(cause)); setBusy(false); }
  }

  return <main className={styles.page}>
    <BrandMark />
    <form className={styles.card} aria-labelledby="terms-title"
      onSubmit={event => { event.preventDefault(); if (agreed && age) void run(async () => onAccepted(await api.acceptTerms(version))); }}>
      <h1 id="terms-title">{t("title")}</h1>
      <p className="lede">{t("lede")}</p>
      <ul className={styles.rules}><li>{t("ruleRespect")}</li><li>{t("ruleContent")}</li><li>{t("ruleReport")}</li></ul>
      <div className="checkbox-label"><input type="checkbox" id="terms-agree" checked={agreed} disabled={busy} onChange={event => setAgreed(event.target.checked)} />
        <span><label htmlFor="terms-agree">{t("agreeLabel")}</label> <LegalLinks text="agree" /></span></div>
      <label className="checkbox-label"><input type="checkbox" checked={age} disabled={busy} onChange={event => setAge(event.target.checked)} />{t("age")}</label>
      {error && <p className="inline-error" role="alert">{error}</p>}
      <button type="submit" className="button primary full large" disabled={busy || !agreed || !age}>{t("accept")}</button>
      <p className={styles.account}><Avatar name={user.name} src={user.avatar} still={user.avatarStill} size="xs" />{ta("signedInAs", { name: user.name })}</p>
      <p className={styles.leave}>
        <button type="button" className="link-button" disabled={busy} onClick={() => void run(onLogout)}>{t("logout")}</button>
        <button type="button" className="link-button subtle" disabled={busy} onClick={() => setDeleting(true)}>{ts("deleteAccount")}</button>
      </p>
    </form>
    {deleting && <Suspense fallback={null}><DeleteAccountDialog onClose={() => setDeleting(false)}
      onConfirm={async () => { await api.deleteAccount(); onAccountDeleted(); }} /></Suspense>}
  </main>;
}
