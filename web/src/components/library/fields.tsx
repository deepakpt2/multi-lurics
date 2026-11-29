"use client";

import { useId } from "react";
import { useFieldError } from "../form";

type FieldErrors = { field: string; code: string }[];

/** A labelled control with the server's complaint about `name` under it. */
export function Row({
  name,
  label,
  hint,
  errors,
  children,
}: {
  name: string;
  label: string;
  hint?: string;
  errors: FieldErrors;
  children: (props: { id: string; "aria-invalid"?: true; "aria-describedby"?: string }) => React.ReactNode;
}) {
  const id = useId();
  const error = useFieldError(errors, name);
  const described = [hint && `${id}-hint`, error && `${id}-err`].filter(Boolean).join(" ") || undefined;
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {children({ id, "aria-invalid": error ? true : undefined, "aria-describedby": described })}
      {hint && (
        <p id={`${id}-hint`} className="muted small">
          {hint}
        </p>
      )}
      {error && (
        <p id={`${id}-err`} className="field-error">
          {error}
        </p>
      )}
    </div>
  );
}

export function Input({
  name,
  label,
  hint,
  errors,
  value,
  onChange,
  type = "text",
}: {
  name: string;
  label: string;
  hint?: string;
  errors: FieldErrors;
  value: string;
  onChange: (value: string) => void;
  type?: "text" | "number";
}) {
  return (
    <Row name={name} label={label} hint={hint} errors={errors}>
      {(p) => <input {...p} name={name} type={type} dir="auto" value={value} onChange={(e) => onChange(e.target.value)} />}
    </Row>
  );
}
