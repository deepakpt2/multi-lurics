"use client";

import { useTransition } from "react";
import { useRouter } from "@/i18n/navigation";

/**
 * Moves to another address as a transition, so the current page stays usable and `pending` says that
 * the next one is on its way.
 */
export function useNavigate() {
  const router = useRouter();
  const [pending, start] = useTransition();
  return { pending, refresh: () => router.refresh(), push: (href: string) => start(() => router.push(href)) };
}
