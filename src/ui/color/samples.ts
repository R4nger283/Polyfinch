/** Small pictures of the ready materials. */
const files = import.meta.glob<string>('./samples/*.webp', {
  eager: true,
  import: 'default',
  query: '?url',
});

export const samplePicture = (key: string): string | undefined => files[`./samples/${key}.webp`];
