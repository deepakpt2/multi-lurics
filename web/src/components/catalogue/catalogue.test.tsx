import { describe, expect, it } from "vitest";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, problem, renderIntl } from "@/test/utils";
import { push } from "@/test/setup";
import { ArtistDetail, ArtistEdit, ArtistList } from "./artists";

const T = "2026-01-01T00:00:00Z";
const disp = (text: string, over: Record<string, unknown> = {}) => ({
  text, description: null, language: "en", script: null, dir: "ltr", fallback: false, resolution: "requested", ...over,
});
const artist = (over: Record<string, unknown> = {}) => {
  const a = {
    id: "a1", name: "فيروز", kind: "person", disambiguation: null, version: 1,
    created_by: "u1", created_at: T, updated_at: T, credits: [], ...over,
  };
  return { display: disp(String(a.name)), ...a };
};
async function body(req: Request) {
  return JSON.parse(await req.clone().text());
}

describe("artist edit", () => {
  it("stale version: shows the conflict, reloads the latest version, never merges", async () => {
    let version = 1;
    const { calls } = mockFetch({
      "GET /api/v1/artists/a1": () => json(200, artist({ version, name: version === 1 ? "Old name" : "Their name" })),
      "PATCH /api/v1/artists/a1": () => {
        version = 2;
        return problem(409, "version_conflict", { current_version: 2 });
      },
    });
    renderIntl(<ArtistEdit id="a1" />);
    const name = await screen.findByLabelText("Name");
    expect(name).toHaveValue("Old name");
    await userEvent.clear(name);
    await userEvent.type(name, "My name");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Someone else changed this")).toBeInTheDocument();
    expect((await body(calls.at(-1)!)).expected_version).toBe(1);

    await userEvent.click(screen.getByRole("button", { name: "Load latest version" }));
    expect(await screen.findByDisplayValue("Their name")).toBeInTheDocument();
    expect(screen.queryByText("Someone else changed this")).not.toBeInTheDocument();
    expect(push).not.toHaveBeenCalled();
  });

  it("forbidden: another member's record shows a permission error", async () => {
    mockFetch({
      "GET /api/v1/artists/a1": () => json(200, artist()),
      "PATCH /api/v1/artists/a1": () => problem(403, "forbidden"),
    });
    renderIntl(<ArtistEdit id="a1" />);
    await userEvent.click(await screen.findByRole("button", { name: "Save" }));
    expect(await screen.findByText("You do not have permission to do this.")).toBeInTheDocument();
  });
});

describe("artist edit, signed out", () => {
  it("unauthorized: an anonymous save asks to sign in and does not navigate", async () => {
    mockFetch({ "GET /api/v1/artists/a1": () => json(200, artist()), "PATCH /api/v1/artists/a1": () => problem(401, "unauthenticated") });
    renderIntl(<ArtistEdit id="a1" />);
    await userEvent.click(await screen.findByRole("button", { name: "Save" }));
    expect(await screen.findByText("Please sign in to continue.")).toBeInTheDocument();
    expect(push).not.toHaveBeenCalled();
  });
});

describe("artist list", () => {
  it("loads, pages with the cursor, and filters by prefix", async () => {
    const { calls } = mockFetch({
      "GET /api/v1/artists": () => {
        const q = new URL(calls.at(-1)!.url).searchParams;
        if (q.get("prefix") === "zz") return json(200, { items: [], next_cursor: null });
        return q.get("cursor")
          ? json(200, { items: [artist({ id: "a2", name: "Second" })], next_cursor: null })
          : json(200, { items: [artist({ name: "First" })], next_cursor: "cur1" });
      },
    });
    renderIntl(<ArtistList query={{}} />);
    expect(screen.getByRole("status")).toHaveTextContent("Loading…");
    expect(await screen.findByRole("link", { name: "First" })).toHaveAttribute("href", "/artists/a1");
    await userEvent.click(screen.getByRole("button", { name: "Load more" }));
    expect(await screen.findByRole("link", { name: "Second" })).toBeInTheDocument();
    expect(new URL(calls.at(-1)!.url).searchParams.get("cursor")).toBe("cur1");
    expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();

    await userEvent.type(screen.getByLabelText("Starts with"), "zz");
    await userEvent.click(screen.getByRole("button", { name: "Filter" }));
    expect(await screen.findByText("No artists found.")).toBeInTheDocument();
  });

  it("server failure shows an error with retry", async () => {
    let n = 0;
    mockFetch({
      "GET /api/v1/artists": () => (n++ === 0 ? problem(503, "unavailable") : json(200, { items: [artist()], next_cursor: null })),
    });
    renderIntl(<ArtistList query={{}} />);
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("link", { name: "فيروز" })).toBeInTheDocument();
  });
});

describe("artist detail", () => {
  it("renders in Arabic with names verbatim and credits linked", async () => {
    mockFetch({
      "GET /api/v1/artists/a1": () =>
        json(200, artist({ credits: [{
          song_id: "s1", song_slug: "kaatrin-mozhi", title: "Kaatrin Mozhi", title_display: disp("Kaatrin Mozhi"),
          role: "composer", role_id: "role1", role_category: "original_songwriter",
          role_display: disp("ملحّن", { language: "ar", dir: "rtl" }),
        }] })),
    });
    renderIntl(<ArtistDetail id="a1" />, "ar");
    const heading = await screen.findByRole("heading", { level: 1 });
    expect(within(heading).getByText("فيروز")).toHaveAttribute("translate", "no");
    expect(screen.getByText("شخص")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Kaatrin Mozhi" })).toHaveAttribute("href", "/song/kaatrin-mozhi");
    expect(screen.getByText("ملحّن", { exact: false })).toBeInTheDocument();
  });

  it("not found shows the localized error", async () => {
    mockFetch({ "GET /api/v1/artists/a1": () => problem(404, "not_found") });
    renderIntl(<ArtistDetail id="a1" />);
    expect(await screen.findByText("We could not find what you were looking for.")).toBeInTheDocument();
  });
});
