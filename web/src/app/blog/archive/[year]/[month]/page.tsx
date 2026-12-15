import type { Metadata } from "next";
import { archiveMetadata, BlogArchivePage } from "@/components/BlogArchivePage";
import { parsePeriod } from "@/lib/blog-archive";

type Props = { params: Promise<{ year: string; month: string }>; searchParams: Promise<{ page?: string | string[] }> };

export async function generateMetadata({ params, searchParams }: Props): Promise<Metadata> {
  return archiveMetadata(parsePeriod(await params), searchParams);
}

export default async function Page({ params, searchParams }: Props) {
  return <BlogArchivePage period={parsePeriod(await params)} searchParams={searchParams} />;
}
