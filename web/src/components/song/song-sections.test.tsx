import { describe, expect, it, vi } from "vitest";
import { fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { renderIntl } from "@/test/utils";
import { SongSections, type Section } from "./song-sections";

const fetched = vi.fn();
function Comments() {
  fetched();
  return <p>comment list</p>;
}
const sections: Section[] = [
  { key: "info", tab: "info", node: <p>details</p> },
  { key: "lyrics", tab: "lyrics", node: <p>words</p> },
  { key: "video", tab: "video", phoneOnly: true, node: <p>no video</p> },
  { key: "comments", tab: "comments", phoneOnly: true, lazy: true, node: <Comments /> },
  { key: "more", tab: "info", node: <p>related</p> },
];
const panel = (text: string) => screen.getByText(text).closest(".song-panel")!;
const shown = () => [...document.querySelectorAll(".song-panel[data-active]")].map((p) => p.textContent);
const swipe = (target: Element, dx: number, dy = 0) => {
  fireEvent.touchStart(target, { touches: [{ clientX: 200, clientY: 200 }] });
  fireEvent.touchEnd(target, { changedTouches: [{ clientX: 200 + dx, clientY: 200 + dy }] });
};

describe("song page sections", () => {
  it("serves every section, with the details tab first", () => {
    renderIntl(<SongSections sections={sections} />);
    expect(screen.getByText("words")).toBeInTheDocument();
    expect(shown()).toEqual(["details", "related"]);
    expect(panel("no video")).toHaveAttribute("data-phone-only");
  });

  it("loads comments only once their tab is opened", async () => {
    fetched.mockClear();
    renderIntl(<SongSections sections={sections} />);
    expect(fetched).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Comments" }));
    expect(screen.getByRole("button", { name: "Comments" })).toHaveAttribute("aria-pressed", "true");
    expect(shown()).toEqual(["comment list"]);
  });

  it("moves with the arrows and dots, and stops at the ends", async () => {
    renderIntl(<SongSections sections={sections} />);
    expect(screen.getByRole("button", { name: "Previous section" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Next section" }));
    expect(shown()).toEqual(["words"]);
    await userEvent.click(screen.getByRole("button", { name: "Show Comments" }));
    expect(screen.getByRole("button", { name: "Next section" })).toBeDisabled();
  });

  it("moves with a sideways swipe, not with scrolling or typing", () => {
    renderIntl(<SongSections sections={[...sections, { key: "form", tab: "lyrics", node: <input aria-label="note" /> }]} />);
    const area = document.querySelector(".song-panels")!;
    swipe(area, -120);
    expect(shown()[0]).toBe("words");
    swipe(area, -30);
    swipe(area, -80, 200);
    swipe(screen.getByLabelText("note"), -120);
    expect(shown()[0]).toBe("words");
    swipe(area, 120);
    expect(shown()).toEqual(["details", "related"]);
  });

  it("mirrors the swipe in a right-to-left page", () => {
    renderIntl(
      <div dir="rtl">
        <SongSections sections={sections} />
      </div>,
    );
    swipe(document.querySelector(".song-panels")!, 120);
    expect(shown()).toEqual(["words"]);
  });
});
