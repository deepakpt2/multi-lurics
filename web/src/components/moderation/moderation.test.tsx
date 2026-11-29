import { describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, problem, renderIntl } from "@/test/utils";
import { push } from "@/test/setup";
import { MyTakedowns, TakedownAppealQueue } from "../legal/appeals";
import { ModerationHub } from "./hub";
import { RecordTools } from "./record-tools";
import { RemovedContent } from "./removals";
import { Terms } from "./terms";

vi.mock("next/navigation", () => ({ useSearchParams: () => new URLSearchParams(""), useRouter: () => ({ push: vi.fn() }), usePathname: () => "/" }));

const me = (roles: string[]) => () => json(200, { id: "me", email: "me@example.com", display_name: "Me", roles, created_at: "2026-03-01T00:00:00Z" });
const page = (items: unknown[]) => () => json(200, { items, next_cursor: null });
const writes = (calls: Request[]) => calls.filter((c) => c.method !== "GET");
const sent = async (calls: Request[], path: string) => calls.find((c) => c.method !== "GET" && new URL(c.url).pathname === path)!.clone().json();

describe("RecordTools", () => {
  it("is not shown to members", async () => {
    const { calls } = mockFetch({ "GET /api/v1/me": me([]) });
    const { container } = renderIntl(<RecordTools kind="song" id="s1" version={1} />);
    await waitFor(() => expect(calls.length).toBe(1));
    expect(container).toBeEmptyDOMElement();
  });

  it("removes only after a reason is given; moderators are not offered a merge", async () => {
    const { calls } = mockFetch({ "GET /api/v1/me": me(["moderator"]), "POST /api/v1/moderation/removals": () => json(201, { id: "r1" }) });
    renderIntl(<RecordTools kind="song" id="s1" version={1} />);
    await userEvent.click(await screen.findByRole("button", { name: "Remove song" }));
    expect(screen.queryByRole("button", { name: "Merge into another song" })).toBeNull();
    const dialog = screen.getByRole("dialog");
    const go = within(dialog).getByRole("button", { name: "Remove" });
    expect(go).toBeDisabled();
    await userEvent.type(within(dialog).getByRole("textbox"), "spam");
    await userEvent.click(go);
    await waitFor(() => expect(push).toHaveBeenCalledWith("/moderation/removed"));
    expect(await sent(calls, "/api/v1/moderation/removals")).toEqual({ kind: "song", target_id: "s1", reason: "spam" });
  });
});

describe("RemovedContent", () => {
  const removal = { id: "r1", kind: "lyric", target_id: "c1", label: "words", context: "Rain", reason: "spam", removed_by_name: "Mod", removed_at: "2026-03-01T00:00:00Z", restored_at: null, subject_user: "u1", subject_name: "Asha" };

  it("restores an item, and says why when it cannot", async () => {
    let refuse = true;
    mockFetch({
      "GET /api/v1/me": me(["moderator"]),
      "GET /api/v1/moderation/removals": page([removal]),
      "POST /api/v1/moderation/removals/r1/restore": () => (refuse ? problem(409, "song_hidden") : json(200, { ...removal, restored_at: "2026-03-02T00:00:00Z", restored_by_name: "Me" })),
    });
    renderIntl(<RemovedContent />);
    const item = await screen.findByTestId("removal");
    expect(within(item).getByText("Rain")).toBeInTheDocument();
    await userEvent.click(within(item).getByRole("button", { name: "Restore" }));
    const alert = await within(item).findByRole("alert");
    expect(alert).not.toHaveTextContent("Something went wrong");
    refuse = false;
    await userEvent.click(within(item).getByRole("button", { name: "Restore" }));
    await waitFor(() => expect(within(item).queryByRole("button", { name: "Restore" })).toBeNull());
    expect(within(item).getByText(/Restored by Me/)).toBeInTheDocument();
  });
});

describe("Terms", () => {
  const terms = [
    { id: "t1", name: "Mohnam", version: 1, songs: 1 },
    { id: "t2", name: "Mohanam", version: 3, songs: 4 },
  ];

  it("offers to merge, inside the dialog, when the corrected name is taken", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/me": me(["admin"]),
      "GET /api/v1/moderation/terms/raga": () => json(200, { items: terms }),
      "PATCH /api/v1/moderation/terms/raga/t1": () => problem(409, "name_taken", { existing_id: "t2" }),
      "POST /api/v1/entities/merges": () => json(200, {}),
    });
    renderIntl(<Terms />);
    const [first] = await screen.findAllByTestId("term");
    await userEvent.click(within(first).getByRole("button", { name: "Rename" }));
    const rename = screen.getByRole("dialog");
    await userEvent.clear(within(rename).getByRole("textbox"));
    await userEvent.type(within(rename).getByRole("textbox"), "Mohanam");
    await userEvent.click(within(rename).getByRole("button", { name: "Rename" }));
    await userEvent.click(await within(rename).findByRole("button", { name: "Merge into another" }));
    const merge = screen.getByRole("dialog");
    expect(within(merge).getByRole("combobox")).toHaveValue("t2");
    await userEvent.click(within(merge).getByRole("button", { name: "Merge" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(await sent(calls, "/api/v1/entities/merges")).toEqual({ entity_type: "raga", from_id: "t1", into_id: "t2", expected_from_version: 1, expected_into_version: 3 });
  });
});

describe("ModerationHub", () => {
  const summary = { lyrics: 2, corrections: 1, reports: 0, appeals: 0, images: 0, proposals: 0, translations: 0, aliases: 0, legal_notices: 0, legal_appeals: 4 };

  it("counts what is waiting and shows administration to administrators only", async () => {
    mockFetch({ "GET /api/v1/me": me(["moderator"]), "GET /api/v1/moderation/summary": () => json(200, summary) });
    const first = renderIntl(<ModerationHub />);
    expect(await screen.findByLabelText("3 waiting")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: /Users/ })).toBeNull();
    for (const [name, href] of [["Songs", "/songs"], ["Artists", "/artists"], ["Albums", "/albums"]]) expect(screen.getByRole("link", { name })).toHaveAttribute("href", href);
    first.unmount();
    mockFetch({ "GET /api/v1/me": me(["admin"]), "GET /api/v1/moderation/summary": () => json(200, summary) });
    renderIntl(<ModerationHub />);
    expect(await screen.findByRole("link", { name: /Users/ })).toHaveAttribute("href", "/admin/users");
    expect(await screen.findByLabelText("4 waiting")).toBeInTheDocument();
  });
});

describe("takedown appeals", () => {
  it("lets a contributor appeal their own takedown", async () => {
    const takedown = { notice_id: "n1", reference: "LN-1", kind: "copyright", statement: "", status: "taken_down", decided_at: null, decision_note: null, contribution_id: "c1", song_id: "s1", song_title: "Rain", appeal_status: null };
    const { calls } = mockFetch({
      "GET /api/v1/me/legal-notices": () => json(200, { items: [takedown] }),
      "POST /api/v1/legal/notices/n1/appeal": () => json(201, {}),
    });
    renderIntl(<MyTakedowns />);
    await userEvent.click(await screen.findByRole("button", { name: "Appeal this takedown" }));
    const dialog = screen.getByRole("dialog");
    const go = within(dialog).getByRole("button", { name: "Send appeal" });
    await userEvent.type(within(dialog).getByRole("textbox"), "too short");
    expect(go).toBeDisabled();
    await userEvent.type(within(dialog).getByRole("textbox"), " — I wrote these words myself.");
    await userEvent.click(go);
    await waitFor(() => expect(writes(calls)).toHaveLength(1));
  });

  it("shows an administrator both sides and records the decision", async () => {
    const appeal = { id: "a1", notice_id: "n1", status: "open", statement: "mine", decision_note: null, notice: { reference: "LN-1", kind: "copyright", statement: "theirs", contribution_id: "c1", song_title: "Rain", decision_note: null } };
    const { calls } = mockFetch({
      "GET /api/v1/admin/legal/appeals": page([appeal]),
      "POST /api/v1/admin/legal/appeals/a1/decide": () => json(200, { ...appeal, status: "upheld" }),
    });
    renderIntl(<TakedownAppealQueue />);
    const item = await screen.findByTestId("takedown-appeal");
    expect(item).toHaveTextContent("theirs");
    expect(item).toHaveTextContent("mine");
    await userEvent.click(within(item).getByRole("button", { name: "Uphold appeal and restore" }));
    await waitFor(() => expect(writes(calls)).toHaveLength(1));
    expect(await sent(calls, "/api/v1/admin/legal/appeals/a1/decide")).toEqual({ uphold: true, note: null });
  });
});
