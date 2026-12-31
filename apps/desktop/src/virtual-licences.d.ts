declare module "virtual:licences" {
  const licences: {
    packages: {
      name: string;
      version: string;
      license: string;
      source: string | null;
      /** Where its texts are in `texts`. */
      texts: number[];
    }[];
    texts: string[];
  };
  export default licences;
}
