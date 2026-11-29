import { Breadcrumbs, type Crumb } from "../breadcrumbs";

/** The green band at the top of every browse page: where it is, what it is, and the search that filters it. */
export function BrowseHero({ crumbs, title, lead, children }: { crumbs: Crumb[]; title?: React.ReactNode; lead?: React.ReactNode; children: React.ReactNode }) {
  return (
    <header className="browse-hero">
      <Breadcrumbs items={crumbs} />
      {lead ?? <h1>{title}</h1>}
      {children}
    </header>
  );
}
