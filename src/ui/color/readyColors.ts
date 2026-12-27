/** To begin with: they go well together and with the colour of the clay. */
export const readyColors = [
  { id: 'white', color: '#f4f2ec' },
  { id: 'grey', color: '#9aa09d' },
  { id: 'black', color: '#2f3331' },
  { id: 'brown', color: '#8b5a3a' },
  { id: 'skin', color: '#efc49c' },
  { id: 'red', color: '#d2433c' },
  { id: 'orange', color: '#e98438' },
  { id: 'yellow', color: '#f1c445' },
  { id: 'lime', color: '#93bf4a' },
  { id: 'green', color: '#3e9a5c' },
  { id: 'turquoise', color: '#38b2a5' },
  { id: 'blue', color: '#3d86d8' },
  { id: 'navy', color: '#2d4a8c' },
  { id: 'purple', color: '#7d5bc6' },
  { id: 'pink', color: '#e37ba7' },
] as const;

export type ReadyColor = (typeof readyColors)[number];
