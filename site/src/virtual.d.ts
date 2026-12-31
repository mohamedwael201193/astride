declare module 'virtual:find' {
  const found: import('../build/text').Found[];
  export default found;
}
declare module '*.md' {
  const page: import('../build/text').Page;
  export default page;
}
