"use client";

import { useEffect, useState } from "react";
import { api, call, type User } from "@/api/client";
import { usePathname } from "@/i18n/navigation";

/** Current user from the session cookie: `undefined` while loading, `null` when signed out.
 *  Re-checked on every navigation so the header follows sign-in and sign-out.
 *  This only shapes the UI; the server authorizes every request. */
export function useSession() {
  const pathname = usePathname();
  // `at` is the page the answer was fetched for: until the next one arrives, it may be out of date.
  const [{ user, at }, setSession] = useState<{ user: User | null | undefined; at?: string }>({ user: undefined });
  useEffect(() => {
    let live = true;
    call(api.GET("/api/v1/me")).then(
      (u) => live && setSession({ user: u, at: pathname }),
      () => live && setSession({ user: null, at: pathname }),
    );
    return () => {
      live = false;
    };
  }, [pathname]);
  const has = (role: "moderator" | "admin") => !!user?.roles.includes("admin") || !!user?.roles.includes(role);
  const owesPassword = at === pathname && !!user?.must_change_password;
  return { user, isModerator: has("moderator"), isAdmin: has("admin"), owesPassword };
}
