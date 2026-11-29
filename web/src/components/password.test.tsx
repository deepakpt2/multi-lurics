import { describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, problem, renderIntl } from "@/test/utils";
import { push, replace } from "@/test/setup";
import { LoginForm } from "./auth-forms";
import { ChangePasswordForm, ChangePasswordView } from "./password";
import { SiteHeader } from "./site-header";

const user = (must: boolean) => ({ id: "u1", email: "u@example.com", display_name: "U", roles: [], created_at: "2026-03-01T00:00:00Z", must_change_password: must });
const NEW = "a wholly different password";
const type = (label: string, text: string) => userEvent.type(screen.getByLabelText(label), text);
const posts = (calls: Request[]) => calls.filter((c) => c.method === "POST");

describe("changing a password", () => {
  it("sends nothing until the two new passwords match, then sends the current one with them", async () => {
    const { calls } = mockFetch({ "POST /api/v1/me/password": () => new Response(null, { status: 204 }) });
    renderIntl(<ChangePasswordForm />);
    await type("Current password", "the old password");
    await type("New password", NEW);
    await type("Confirm new password", `${NEW}!`);
    await userEvent.click(screen.getByRole("button", { name: "Change password" }));
    expect(screen.getByText("The two passwords do not match.")).toBeInTheDocument();
    expect(calls).toHaveLength(0);
    await userEvent.type(screen.getByLabelText("Confirm new password"), "{Backspace}");
    await userEvent.click(screen.getByRole("button", { name: "Change password" }));
    expect(await screen.findByText(/Your password has been changed/)).toBeInTheDocument();
    expect(await posts(calls)[0].clone().json()).toEqual({ current_password: "the old password", new_password: NEW });
    expect(screen.getByLabelText("New password")).toHaveValue("");
  });

  it("says when the current password is wrong", async () => {
    mockFetch({ "POST /api/v1/me/password": () => problem(422, "validation_failed", { errors: [{ field: "current_password", code: "incorrect" }] }) });
    renderIntl(<ChangePasswordForm />);
    await type("Current password", "wrong");
    await type("New password", NEW);
    await type("Confirm new password", NEW);
    await userEvent.click(screen.getByRole("button", { name: "Change password" }));
    expect(await screen.findByText("That is not your current password.")).toBeInTheDocument();
  });

  it("when an administrator requires it, asks only for the new one and then moves on", async () => {
    const { calls } = mockFetch({ "GET /api/v1/me": () => json(200, user(true)), "POST /api/v1/me/password": () => new Response(null, { status: 204 }) });
    renderIntl(<ChangePasswordView />);
    expect(await screen.findByRole("heading", { name: "Choose a new password" })).toBeInTheDocument();
    expect(screen.queryByLabelText("Current password")).toBeNull();
    await type("New password", NEW);
    await type("Confirm new password", NEW);
    await userEvent.click(screen.getByRole("button", { name: "Change password" }));
    await waitFor(() => expect(push).toHaveBeenCalledWith("/account"));
    expect(await posts(calls)[0].clone().json()).toEqual({ current_password: null, new_password: NEW });
  });

  it("sends someone who owes a new password to it, after signing in and from any other page", async () => {
    mockFetch({ "GET /api/v1/me": () => json(200, user(true)), "GET /api/v1/captcha": () => json(200, { enabled: false }), "GET /api/v1/auth/providers": () => json(200, { google: false }), "POST /api/v1/auth/login": () => json(200, user(true)) });
    const header = renderIntl(<SiteHeader />);
    await waitFor(() => expect(replace).toHaveBeenCalledWith("/change-password"));
    header.unmount();
    renderIntl(<LoginForm />);
    await type("Email", "u@example.com");
    await type("Password", "the old password");
    await userEvent.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(push).toHaveBeenCalledWith("/change-password"));
  });

  it("leaves everyone else where they are", async () => {
    mockFetch({ "GET /api/v1/me": () => json(200, user(false)) });
    renderIntl(<SiteHeader />);
    await screen.findByRole("button", { name: "Menu" });
    expect(replace).not.toHaveBeenCalled();
  });
});
