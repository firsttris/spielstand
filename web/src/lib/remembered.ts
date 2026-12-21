/** A choice kept in the browser, so links without it (sidebar, breadcrumb) still get it. Storage
 * access can be denied; then the choice lives only in the address. */
export const remembered = (key: string): string | null => {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
};

export const remember = (key: string, value: string): void => {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Without storage the choice is only kept in the address.
  }
};
