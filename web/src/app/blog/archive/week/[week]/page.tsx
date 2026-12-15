import type { Metadata } from "next";
import { archiveMetadata, BlogArchivePage } from "@/components/BlogArchivePage";
import { parsePeriod } from "@/lib/blog-archive";

/// A week, by the Monday it starts on. `week` is a static segment, so it wins
/// over `[year]` beside it and a year can never be read as one.
type Props = { params: Promise<{ week: string }>; searchParams: Promise<{ page?: string | string[] }> };

export async function generateMetadata({ params, searchParams }: Props): Promise<Metadata> {
  return archiveMetadata(parsePeriod(await params), searchParams);
}

export default async function Page({ params, searchParams }: Props) {
  return <BlogArchivePage period={parsePeriod(await params)} searchParams={searchParams} />;
}
