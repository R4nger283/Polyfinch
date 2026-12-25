/** The web view needs no command of the shell for this, so it is the same everywhere. */
export async function copyText(text: string): Promise<void> {
  await navigator.clipboard.writeText(text);
}
