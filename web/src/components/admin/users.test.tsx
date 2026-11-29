import { describe, expect, it, vi } from "vitest";
import { useState } from "react";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, problem, renderIntl } from "@/test/utils";
import { SiteHeader } from "../site-header";
import { UserCard, UsersAdmin } from "./users";

vi.mock("next/navigation", () => ({ useSearchParams: () => new URLSearchParams(""), useRouter: () => ({ push: vi.fn() }), usePathname: () => "/" }));

const me = (roles: string[]) => ({ id: "me", email: "me@example.com", display_name: "Me", roles, created_at: "2026-03-01T00:00:00Z" });
const row = (id: string, name: string, roles: string[] = [], status = "active") => ({ id, email: `${name}@example.com`, display_name: name, status, roles, created_at: "2026-03-01T00:00:00Z" });
const links = () => screen.queryAllByRole("link").map((a) => a.textContent);

describe("header follows the session", () => {
  it("signed out: sign in and register, nothing restricted, no language switcher", async () => {
    mockFetch({ "GET /api/v1/me": () => problem(401, "unauthenticated") });
    renderIntl(<SiteHeader />);
    expect(await screen.findByRole("link", { name: "Sign in" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Create account" })).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Moderation" })).toBeNull();
    expect(screen.queryByRole("navigation", { name: "Language" })).toBeNull();
    expect(screen.queryByText("العربية")).toBeNull();
  });

  it("signed in: no sign-in links; a plain member has no moderation or users entry", async () => {
    mockFetch({ "GET /api/v1/me": () => json(200, me([])) });
    renderIntl(<SiteHeader />);
    await userEvent.click(await screen.findByRole("button", { name: "Menu" }));
    expect(await screen.findByRole("menuitem", { name: "Account" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Sign out" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Moderation" })).toBeNull();
    expect(screen.queryByRole("menuitem", { name: "Users" })).toBeNull();
    expect(links()).not.toContain("Sign in");
    expect(links()).not.toContain("Create account");
  });

  it("moderators see Moderation, only admins see Users", async () => {
    mockFetch({ "GET /api/v1/me": () => json(200, me(["moderator"])) });
    const first = renderIntl(<SiteHeader />);
    await userEvent.click(await screen.findByRole("button", { name: "Menu" }));
    expect(await screen.findByRole("menuitem", { name: "Moderation" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Users" })).toBeNull();
    first.unmount();
    mockFetch({ "GET /api/v1/me": () => json(200, me(["admin"])) });
    renderIntl(<SiteHeader />);
    await userEvent.click(await screen.findByRole("button", { name: "Menu" }));
    expect(await screen.findByRole("menuitem", { name: "Users" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: "Moderation" })).toBeInTheDocument();
  });
});

/** Opens a row's action, confirms in the dialog that follows. */
async function ask(row: HTMLElement, action: string) {
  await userEvent.click(within(row).getByRole("button", { name: action }));
  return screen.findByRole("dialog");
}
const confirm = (dialog: HTMLElement, label = "Confirm") => userEvent.click(within(dialog).getByRole("button", { name: label }));
const sent = async (calls: Request[], path: string) => calls.find((c) => c.method === "POST" && new URL(c.url).pathname === path)!.clone().json();

describe("UsersAdmin", () => {
  it("lists users, asks before granting or removing a role, never offers actions on yourself", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/me": () => json(200, me(["admin"])),
      "GET /api/v1/admin/users": () => json(200, { items: [row("me", "Me", ["admin"]), row("u1", "Asha")], next_cursor: null }),
      "PUT /api/v1/admin/users/u1/roles/moderator": () => json(200, row("u1", "Asha", ["moderator"])),
      "DELETE /api/v1/admin/users/u1/roles/moderator": () => json(200, row("u1", "Asha")),
    });
    renderIntl(<UsersAdmin />);
    const rows = await screen.findAllByTestId("user-row");
    expect(within(rows[0]).queryByRole("button")).toBeNull();
    const writes = () => calls.filter((c) => c.method !== "GET").map((c) => c.method);

    const grant = await ask(rows[1], "Make moderator");
    await userEvent.click(within(grant).getByRole("button", { name: "Cancel" }));
    expect(writes()).toEqual([]);
    await confirm(await ask(rows[1], "Make moderator"));
    await within(rows[1]).findByRole("button", { name: "Remove moderator" });
    await confirm(await ask(rows[1], "Remove moderator"));
    await within(rows[1]).findByRole("button", { name: "Make moderator" });
    expect(writes()).toEqual(["PUT", "DELETE"]);
    expect(screen.queryByRole("button", { name: /delete/i })).toBeNull();
  });

  it("requires a password change from an account's own page, after asking", async () => {
    const asha = row("u2", "Asha");
    const { calls } = mockFetch({
      "GET /api/v1/me": () => json(200, me(["admin"])),
      "POST /api/v1/admin/users/u2/require-password-change": () => json(200, { ...asha, must_change_password: true }),
    });
    function Page() {
      const [u, setU] = useState<Parameters<typeof UserCard>[0]["u"]>({ ...asha, must_change_password: false });
      return <UserCard u={u} self={false} detail onChange={setU} />;
    }
    renderIntl(<Page />);
    await userEvent.click(screen.getByRole("button", { name: "Require password change" }));
    expect(calls.filter((c) => c.method === "POST")).toHaveLength(0);
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Confirm" }));
    expect(await screen.findByText("Must change password")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Require password change" })).toBeNull();
  });

  it("disables an account only once a reason and what happens to the contributions are given", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/me": () => json(200, me(["admin"])),
      "GET /api/v1/admin/users": () => json(200, { items: [row("u1", "Asha")], next_cursor: null }),
      "POST /api/v1/admin/users/u1/disable": () => json(200, { user: row("u1", "Asha", [], "disabled"), removed: 0, restored: 0, not_restored: [] }),
    });
    renderIntl(<UsersAdmin />);
    const [card] = await screen.findAllByTestId("user-row");
    const dialog = await ask(card, "Disable account");
    const go = within(dialog).getByRole("button", { name: "Disable account" });
    // Nothing is chosen for the administrator.
    for (const radio of within(dialog).getAllByRole("radio")) expect(radio).not.toBeChecked();
    expect(go).toBeDisabled();
    await userEvent.type(within(dialog).getByRole("textbox"), "spam");
    expect(go).toBeDisabled();
    await userEvent.click(within(dialog).getByRole("radio", { name: /^Keep/ }));
    await userEvent.click(go);
    expect(await within(card).findByRole("button", { name: "Enable account" })).toBeInTheDocument();
    expect(within(card).getByText("Disabled")).toBeInTheDocument();
    expect(await sent(calls, "/api/v1/admin/users/u1/disable")).toEqual({ content: "keep", items: [], reason: "spam" });
  });

  it("lets the administrator pick what to remove", async () => {
    const item = (kind: string, id: string, label: string, extra: object = {}) => ({ kind, id, label, context: null, created_at: "2026-03-01T00:00:00Z", state: "published", removable: true, shared: false, song_id: null, removal_id: null, ...extra });
    const { calls } = mockFetch({
      "GET /api/v1/me": () => json(200, me(["admin"])),
      "GET /api/v1/admin/users": () => json(200, { items: [row("u1", "Asha")], next_cursor: null }),
      "GET /api/v1/admin/users/u1/activity": () =>
        json(200, {
          user: row("u1", "Asha"),
          items: [item("song", "s1", "Rain", { shared: true }), item("comment", "c1", "rude"), item("comment", "c2", "kind"), item("lyric", "l1", "gone", { removable: false, state: "removed" })],
          truncated: false,
          reports_against: [],
        }),
      "POST /api/v1/admin/users/u1/disable": () => json(200, { user: row("u1", "Asha", [], "disabled"), removed: 1, restored: 0, not_restored: [] }),
    });
    renderIntl(<UsersAdmin />);
    const [card] = await screen.findAllByTestId("user-row");
    const dialog = await ask(card, "Disable account");
    await userEvent.type(within(dialog).getByRole("textbox"), "spam");
    await userEvent.click(within(dialog).getByRole("radio", { name: /^Choose/ }));
    const go = within(dialog).getByRole("button", { name: "Disable account" });
    expect(go).toBeDisabled();
    await userEvent.click(await within(dialog).findByRole("checkbox", { name: "rude" }));
    // What is already down is not offered.
    expect(within(dialog).queryByRole("checkbox", { name: "gone" })).toBeNull();
    expect(within(dialog).getByRole("checkbox", { name: /Rain/ })).not.toBeChecked();
    await userEvent.click(go);
    await within(card).findByRole("button", { name: "Enable account" });
    expect(await sent(calls, "/api/v1/admin/users/u1/disable")).toEqual({ content: "selected", items: [{ kind: "comment", id: "c1" }], reason: "spam" });
  });

  it("offers to restore on enabling, with what the disabling removed already ticked", async () => {
    const removal = (id: string, label: string, batch_id: string | null) => ({ id, kind: "comment", target_id: `t-${id}`, label, context: null, batch_id, reason: "spam", removed_at: "2026-03-01T00:00:00Z", removed_by: "me", removed_by_name: "Me" });
    const { calls } = mockFetch({
      "GET /api/v1/me": () => json(200, me(["admin"])),
      "GET /api/v1/admin/users": () => json(200, { items: [row("u1", "Asha", [], "disabled")], next_cursor: null }),
      "GET /api/v1/moderation/removals": () => json(200, { items: [removal("r1", "with the account", "b1"), removal("r2", "on its own", null)], next_cursor: null }),
      "POST /api/v1/admin/users/u1/enable": () => json(200, { user: row("u1", "Asha"), removed: 0, restored: 1, not_restored: [] }),
    });
    renderIntl(<UsersAdmin />);
    const [card] = await screen.findAllByTestId("user-row");
    const dialog = await ask(card, "Enable account");
    expect(await within(dialog).findByRole("checkbox", { name: /with the account/ })).toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: /on its own/ })).not.toBeChecked();
    await userEvent.click(within(dialog).getByRole("button", { name: "Enable account" }));
    await within(card).findByRole("button", { name: "Disable account" });
    expect(await sent(calls, "/api/v1/admin/users/u1/enable")).toEqual({ restore: ["r1"] });
  });

  it("keeps the dialog open with the reason when the server refuses", async () => {
    mockFetch({
      "GET /api/v1/me": () => json(200, me(["admin"])),
      "GET /api/v1/admin/users": () => json(200, { items: [row("u2", "Ravi")], next_cursor: null }),
      "POST /api/v1/admin/users/u2/disable": () => problem(403, "forbidden"),
    });
    renderIntl(<UsersAdmin />);
    const [card] = await screen.findAllByTestId("user-row");
    const dialog = await ask(card, "Disable account");
    await userEvent.type(within(dialog).getByRole("textbox"), "spam");
    await userEvent.click(within(dialog).getByRole("radio", { name: /^Keep/ }));
    await userEvent.click(within(dialog).getByRole("button", { name: "Disable account" }));
    await waitFor(() => expect(within(dialog).getByRole("alert")).toBeInTheDocument());
    expect(screen.getByRole("dialog")).toBe(dialog);
    expect(within(card).getByText("Active")).toBeInTheDocument();
  });
});
