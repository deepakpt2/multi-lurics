"use client";

import { useCallback, useEffect, useState } from "react";
import { useTranslations } from "next-intl";
import { api, ApiProblem, call, type User } from "@/api/client";
import { Link, useRouter } from "@/i18n/navigation";
import { PASSWORD_MIN } from "./auth-forms";
import { Field, formValues, useSubmit } from "./form";
import { EmptyState, ErrorState, LoadingState, ProblemAlert } from "./states";

/**
 * Sets a new password for the signed-in account. `required` is the change an administrator asks for: the
 * person has just signed in, so the current password is not asked for again.
 */
export function ChangePasswordForm({ required, onDone }: { required?: boolean; onDone?: () => void }) {
  const t = useTranslations();
  const [mismatch, setMismatch] = useState(false);
  const s = useSubmit(async (v: Record<string, string>, form: HTMLFormElement) => {
    await call(api.POST("/api/v1/me/password", { body: { current_password: required ? null : v.current_password, new_password: v.new_password } }));
    form.reset();
    onDone?.();
  });
  const errors = mismatch ? [{ field: "confirm_password", code: "password_mismatch" }] : s.fieldErrors;
  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        const v = formValues(e.currentTarget);
        const differ = v.new_password !== v.confirm_password;
        setMismatch(differ);
        if (!differ) void s.submit(v, e.currentTarget);
      }}
    >
      {!mismatch && s.error !== undefined && <ProblemAlert error={s.error} />}
      {!mismatch && s.state.status === "success" && (
        <div className="alert alert-success" role="status" data-state="success">
          <p>{t("account.password.changed")}</p>
        </div>
      )}
      {!required && <Field name="current_password" type="password" autoComplete="current-password" fieldErrors={errors} />}
      <Field name="new_password" type="password" autoComplete="new-password" hint={t("hints.password", { min: PASSWORD_MIN })} fieldErrors={errors} />
      <Field name="confirm_password" type="password" autoComplete="new-password" fieldErrors={errors} />
      <button className="button primary" type="submit" disabled={s.submitting} aria-busy={s.submitting}>
        {s.submitting ? t("common.submitting") : t("account.password.submit")}
      </button>
    </form>
  );
}

/** Offered beside the form to people who cannot give a current password. */
export function ResetByEmail() {
  const t = useTranslations("account.password");
  return (
    <p className="small muted">
      {t("forgot")} <Link href="/forgot-password">{t("resetLink")}</Link>
    </p>
  );
}

type Load = { status: "loading" } | { status: "signed-out" } | { status: "error"; error: unknown } | { status: "ready"; user: User };

/** The change-password page: where someone who owes a new password is sent. */
export function ChangePasswordView() {
  const t = useTranslations();
  const router = useRouter();
  const [load, setLoad] = useState<Load>({ status: "loading" });
  const fetchMe = useCallback(() => {
    setLoad({ status: "loading" });
    call(api.GET("/api/v1/me")).then(
      (user) => setLoad({ status: "ready", user }),
      (error) => setLoad(error instanceof ApiProblem && error.status === 401 ? { status: "signed-out" } : { status: "error", error }),
    );
  }, []);
  useEffect(fetchMe, [fetchMe]);

  if (load.status === "loading") return <LoadingState />;
  if (load.status === "error") return <ErrorState error={load.error} onRetry={fetchMe} />;
  if (load.status === "signed-out")
    return (
      <EmptyState title={t("account.signedOutTitle")}>
        <Link className="button primary" href="/login">
          {t("nav.signIn")}
        </Link>
      </EmptyState>
    );
  const required = load.user.must_change_password;
  return (
    <>
      <h1>{t(required ? "account.password.requiredTitle" : "account.password.title")}</h1>
      {required && <p>{t("account.password.requiredBody")}</p>}
      <ChangePasswordForm required={required} onDone={required ? () => router.push("/account") : undefined} />
      {!required && <ResetByEmail />}
    </>
  );
}
