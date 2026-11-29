import { describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, problem, renderIntl } from "@/test/utils";
import { LyricsQueue } from "../lyrics/lyrics";
import { ImageQueue } from "../media/image-queue";

const T = "2026-01-01T00:00:00Z";
const lyric = (id: string, title: string, status: string) => ({
  id, song_id: `s-${id}`, song_slug: title.toLowerCase(), song_title: title, type: "original", language: "ml", script: "Mlym", dir: "ltr",
  is_primary: false, status, source_contribution_id: null, created_by: "u1", created_at: T, updated_at: T, head_revision_id: `rev-${id}`,
});
const queue = () => json(200, { items: [lyric("c1", "First", "pending"), lyric("c2", "Second", "approved"), lyric("c3", "Third", "pending")], next_cursor: null });
const posts = (calls: Request[]) => calls.filter((c) => c.method === "POST");
const paths = (calls: Request[]) => posts(calls).map((c) => new URL(c.url).pathname);

describe("deciding several at once", () => {
  it("publishes each selected item with the revision listed, and says what could not be done", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/moderation/contributions": queue,
      "POST /api/v1/contributions/c1/publish": () => json(200, {}),
      "POST /api/v1/contributions/c2/publish": () => problem(409, "stale_revision"),
      "POST /api/v1/contributions/c3/publish": () => json(200, {}),
    });
    renderIntl(<LyricsQueue />);
    const publish = await screen.findByRole("button", { name: "Publish selected (0)" });
    expect(publish).toBeDisabled();
    await userEvent.click(screen.getByRole("checkbox", { name: "Select all shown" }));
    // What is already approved can be published, not approved again.
    expect(screen.getByRole("button", { name: "Approve selected (2)" })).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "Publish selected (3)" }));
    // Nothing is sent before it is confirmed.
    expect(posts(calls)).toHaveLength(0);
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Confirm" }));

    const outcome = await screen.findByText("Done: 2 of 3.");
    expect(outcome.parentElement).toHaveTextContent("Second (Original, Malayalam)");
    expect(paths(calls)).toEqual(["c1", "c2", "c3"].map((id) => `/api/v1/contributions/${id}/publish`));
    expect(await Promise.all(posts(calls).map(async (c) => (await c.clone().json()).expected_parent_revision_id))).toEqual(["rev-c1", "rev-c2", "rev-c3"]);
    expect(new Set(posts(calls).map((c) => c.headers.get("idempotency-key"))).size).toBe(3);
    // The queue is read again, and the outcome stays on screen.
    await waitFor(() => expect(calls.filter((c) => c.method === "GET")).toHaveLength(2));
    expect(screen.getByText("Done: 2 of 3.")).toBeInTheDocument();
  });

  it("decides only what is ticked", async () => {
    const { calls } = mockFetch({ "GET /api/v1/moderation/contributions": queue, "POST /api/v1/contributions/c3/approve": () => json(200, {}) });
    renderIntl(<LyricsQueue />);
    await userEvent.click(await screen.findByRole("checkbox", { name: "Select Third (Original, Malayalam)" }));
    await userEvent.click(screen.getByRole("button", { name: "Approve selected (1)" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Confirm" }));
    expect(await screen.findByText("Done: 1 of 1.")).toBeInTheDocument();
    expect(paths(calls)).toEqual(["/api/v1/contributions/c3/approve"]);
  });

  it("leaves a photo that belongs to a suggestion to be decided with it", async () => {
    const review = (id: string, subject: string, proposal_id: string | null) => ({
      subject, uploader: "Asha", current_id: null, proposal_id,
      image: { id, entity_type: "artist", credit: null, width: 100, height: 100, status: "pending" },
    });
    mockFetch({ "GET /api/v1/moderation/images": () => json(200, { items: [review("i1", "Alone", null), review("i2", "Suggested", "p1")], next_cursor: null }) });
    renderIntl(<ImageQueue />);
    await userEvent.click(await screen.findByRole("checkbox", { name: "Select all shown" }));
    expect(screen.getByRole("button", { name: "Approve selected (1)" })).toBeEnabled();
    expect(screen.queryByRole("checkbox", { name: "Select Suggested" })).not.toBeInTheDocument();
  });
});
