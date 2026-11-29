import { mediaUrl } from "@/lib/images";

/** A work's cover in its own proportions, or a drawing of a book where it has none. */
export function WorkCover({ cover, small }: { cover: string | null | undefined; small?: boolean }) {
  return (
    <span className={small ? "work-cover small" : "work-cover"}>
      {cover ? (
        // Decorative: the work's name always stands beside it.
        // eslint-disable-next-line @next/next/no-img-element
        <img src={mediaUrl(cover, small ? 240 : 640)} alt="" loading="lazy" decoding="async" />
      ) : (
        <BookArt />
      )}
    </span>
  );
}

/** A closed book with a ribbon, on linen. */
function BookArt() {
  return (
    <svg viewBox="0 0 240 360" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <rect width="240" height="360" fill="#d8cfbd" />
      <path d="M0 0H240V110L0 290Z" fill="#e6dece" />
      <ellipse cx="124" cy="304" rx="96" ry="12" fill="#000" opacity="0.1" />
      <rect x="52" y="62" width="144" height="238" rx="8" fill="#efe7d5" />
      <rect x="44" y="54" width="144" height="238" rx="8" fill="#1f3a38" />
      <rect x="44" y="54" width="18" height="238" rx="6" fill="#000" opacity="0.2" />
      <rect x="76" y="82" width="96" height="182" rx="4" fill="none" stroke="#cfc3a8" strokeOpacity="0.7" strokeWidth="2" />
      <circle cx="124" cy="150" r="26" fill="none" stroke="#cfc3a8" strokeWidth="2" />
      <circle cx="124" cy="150" r="5" fill="#cfc3a8" />
      <path d="M100 206H148M108 224H140" stroke="#cfc3a8" strokeWidth="3" strokeLinecap="round" />
      <path d="M150 292V332L160 322L170 332V292Z" fill="#a4553f" />
    </svg>
  );
}
