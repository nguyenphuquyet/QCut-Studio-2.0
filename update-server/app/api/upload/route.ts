import { handleUpload, type HandleUploadBody } from '@vercel/blob/client';
import { isAuthenticated } from '@/lib/auth';
import { blobEnabled } from '@/lib/store';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(request: Request): Promise<Response> {
  let body: HandleUploadBody;
  try {
    body = (await request.json()) as HandleUploadBody;
  } catch {
    return Response.json({ error: 'Dữ liệu upload không hợp lệ' }, { status: 400 });
  }
  try {
    const jsonResponse = await handleUpload({
      body,
      request,
      onBeforeGenerateToken: async () => {
        if (!isAuthenticated(request)) {
          throw new Error('Chưa đăng nhập');
        }
        if (!blobEnabled()) {
          throw new Error('Vercel Blob chưa được cấu hình (thiếu BLOB_READ_WRITE_TOKEN)');
        }
        return {
          allowedContentTypes: [
            'application/octet-stream',
            'application/zip',
            'application/x-msi',
            'application/x-msdownload',
            'application/x-zip-compressed',
            'application/x-tar',
            'application/gzip',
            'application/x-gzip',
            'application/vnd.microsoft.portable-executable',
            'application/x-apple-diskimage',
          ],
          maximumSizeInBytes: 1024 * 1024 * 1024,
          addRandomSuffix: false,
        };
      },
      onUploadCompleted: async () => {
        // Metadata is saved separately from the admin form.
      },
    });
    return Response.json(jsonResponse);
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Upload thất bại';
    return Response.json({ error: message }, { status: 400 });
  }
}
