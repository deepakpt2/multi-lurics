import { describe, expect, it, vi } from "vitest";
import { screen, waitFor } from "@testing-library/react";
import { json, mockFetch, problem, renderIntl } from "@/test/utils";
import { replace } from "@/test/setup";
import { WaitingLyrics } from "../lyrics/lyrics";
import { SongMemberActions } from "./member-actions";
import { SongNotPublic } from "./member-song";

const at = vi.hoisted(() => ({ path: "/" }));
vi.mock("@/i18n/navigation", async () => {
  const { createElement } = await import("react");
  const { replace } = await import("@/test/setup");
  return {
    Link: ({ href, children }: { href: string; children: React.ReactNode }) => createElement("a", { href }, children),
    useRouter: () => ({ push: vi.fn(), replace }),
    usePathname: () => at.path,
  };
});

const me = { id: "u1", email: "u@example.com", display_name: "U", roles: [], email_verified: true };
const signedOut = { "GET /api/v1/me": () => problem(401, "unauthenticated") };

describe("the address of a song without a public page", () => {
  it("answers 'not found' to a signed-out visitor without asking for the song", async () => {
    at.path = "/song/evening-prayer";
    const { calls } = mockFetch(signedOut);
    renderIntl(<SongNotPublic />);
    expect(await screen.findByRole("heading", { name: "Page not found" })).toBeInTheDocument();
    expect(calls.map((c) => new URL(c.url).pathname)).toEqual(["/api/v1/me"]);
  });

  it("asks the server for the song when signed in, and says so when there is none", async () => {
    at.path = "/song/no-such-song";
    const { calls } = mockFetch({ "GET /api/v1/me": () => json(200, me), "GET /api/v1/songs/no-such-song": () => problem(404, "not_found") });
    renderIntl(<SongNotPublic />);
    expect(await screen.findByText("We could not find what you were looking for.")).toBeInTheDocument();
    expect(calls.some((c) => c.url.endsWith("/api/v1/songs/no-such-song"))).toBe(true);
    expect(replace).not.toHaveBeenCalled();
  });

  it("is plain 'not found' for the pages under a song", async () => {
    at.path = "/song/evening-prayer/lyrics";
    mockFetch({ "GET /api/v1/me": () => json(200, me) });
    renderIntl(<SongNotPublic />);
    expect(await screen.findByRole("heading", { name: "Page not found" })).toBeInTheDocument();
  });
});

describe("a signed-in person on a song's public page", () => {
  const waiting = (status: string, id: string) => ({
    contribution: { id, song_id: "s1", song_slug: "take", type: "translation", language: "ar", script: "Arab", dir: "rtl", is_primary: false, status, created_by: "u1" },
    body: "x",
  });

  it("can edit it, and sees the lyrics that are not public yet", async () => {
    mockFetch({ "GET /api/v1/me": () => json(200, me), "GET /api/v1/songs/s1/lyrics": () => json(200, { items: [waiting("published", "c1"), waiting("pending", "c2")] }) });
    renderIntl(
      <>
        <SongMemberActions songId="s1" slug="take" />
        <WaitingLyrics songId="s1" />
      </>,
    );
    expect(await screen.findByRole("link", { name: "Edit" })).toHaveAttribute("href", "/song/take/edit");
    expect(await screen.findByRole("link", { name: "Translation" })).toHaveAttribute("href", "/contributions/c2");
  });

  it("neither is offered when signed out", async () => {
    const { calls } = mockFetch(signedOut);
    const { container } = renderIntl(
      <>
        <SongMemberActions songId="s1" slug="take" />
        <WaitingLyrics songId="s1" />
      </>,
    );
    await waitFor(() => expect(calls.length).toBeGreaterThan(0));
    expect(container).toBeEmptyDOMElement();
  });
});
