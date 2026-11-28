/** The green band at the top of every browse page: what the page is, and the search that filters it. */
export function BrowseHero({ title, lead, children }: { title?: React.ReactNode; lead?: React.ReactNode; children: React.ReactNode }) {
  return (
    <header className="browse-hero">
      {lead ?? <h1>{title}</h1>}
      {children}
    </header>
  );
}
