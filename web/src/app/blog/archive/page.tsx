import type { Metadata } from "next";
import { archiveMetadata, BlogArchivePage } from "@/components/BlogArchivePage";

type Props = { searchParams: Promise<{ page?: string | string[] }> };

export function generateMetadata({ searchParams }: Props): Promise<Metadata> {
  return archiveMetadata({}, searchParams);
}

export default function Page({ searchParams }: Props) {
  return <BlogArchivePage period={{}} searchParams={searchParams} />;
}
