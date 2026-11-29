import { describe, expect, it } from "vitest";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { json, mockFetch, problem, renderIntl, pickLanguage } from "@/test/utils";
import { ContributeButton } from "./contribute";

const me = { id: "u1", email: "u@example.com", display_name: "U", roles: [], email_verified: true };
const page = (items: unknown[]) => ({ items, next_cursor: null });
const refs = {
  "GET /api/v1/languages": () => json(200, page([{ id: "l1", iso639_3: "eng", iso639_1: "en", name_en: "English", endonym: "English", is_rtl: false, default_script: "Latn" }])),
  "GET /api/v1/scripts": () => json(200, page([{ id: "s1", iso15924: "Latn", name_en: "Latin", is_rtl: false }])),
};

describe("contribute button", () => {
  it("asks a signed-out visitor to sign in", async () => {
    mockFetch({ "GET /api/v1/me": () => problem(401, "unauthenticated") });
    renderIntl(<ContributeButton target={{ kind: "song", id: "c1", slug: "kannum" }} />);
    expect(await screen.findByRole("link", { name: "Sign in to contribute" })).toHaveAttribute("href", "/login");
  });

  it("a song's menu adds lyrics in a window on the same page, through the songs API", async () => {
    const { calls } = mockFetch({ "GET /api/v1/me": () => json(200, me), ...refs, "POST /api/v1/songs/c1/lyrics": () => json(201, { id: "c1", statuses: ["pending"], kept_titles: [] }) });
    renderIntl(<ContributeButton target={{ kind: "song", id: "c1", slug: "kannum", title: "Kannum" }} />);
    await userEvent.click(await screen.findByRole("button", { name: "Contribute" }));
    expect(screen.getByRole("menuitem", { name: "Add missing details" })).toHaveAttribute("href", "/song/kannum/complete");
    await userEvent.click(screen.getByRole("menuitem", { name: "Add a transliteration" }));

    const dialog = await screen.findByRole("dialog", { name: "Add lyrics: Kannum" });
    expect(within(dialog).getByRole("radio", { name: "Transliteration" })).toBeChecked();
    await pickLanguage(within(dialog), "eng", /English/, "Language of this text");
    await userEvent.type(within(dialog).getByLabelText("Lyrics"), "kannum kannum");
    await userEvent.click(within(dialog).getByRole("button", { name: "Save lyrics" }));
    expect(await screen.findByText(/once a moderator has checked them/)).toBeInTheDocument();
    expect(await calls.find((c) => c.method === "POST")!.json()).toMatchObject({ type: "transliteration", language: "eng", script: "", body: "kannum kannum" });
    await userEvent.click(screen.getByRole("button", { name: "OK" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("an artist or album page offers its missing details and points to the photo button", async () => {
    mockFetch({ "GET /api/v1/me": () => json(200, me) });
    renderIntl(<ContributeButton target={{ kind: "artist", id: "a1" }} />);
    await userEvent.click(await screen.findByRole("button", { name: "Contribute" }));
    expect(screen.getByRole("menuitem", { name: "Add missing details" })).toHaveAttribute("href", "/artists/a1/complete");
    expect(screen.queryByRole("menuitem", { name: "Add a translation" })).not.toBeInTheDocument();
    expect(screen.getByText(/camera on the picture/)).toBeInTheDocument();
  });
});
