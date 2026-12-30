import type { ReactNode } from "react";

const Icon = ({ children }: { children: ReactNode }) => (
  <svg viewBox="0 0 24 24" width="26" height="26" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    {children}
  </svg>
);

export const Close = () => <Icon><path d="M6 6l12 12M18 6L6 18" /></Icon>;
export const Flip = () => <Icon><path d="M4 10a8 8 0 0 1 14-3.5L20 9M20 4v5h-5M20 14a8 8 0 0 1-14 3.5L4 15M4 20v-5h5" /></Icon>;
export const Tray = () => <Icon><path d="M4 13l2.5-7.5h11L20 13v5.5H4zM4 13h5a3 3 0 0 0 6 0h5" /></Icon>;
export const Send = () => <Icon><path d="M5 12h13M12.5 5.5L19 12l-6.5 6.5" /></Icon>;
export const Check = () => <Icon><path d="M5 12.5l4.5 4.5L19 7.5" /></Icon>;
export const Back = () => <Icon><path d="M15 5l-7 7 7 7" /></Icon>;
