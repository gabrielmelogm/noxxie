//! The profile photo a person sends (`PUT /me/avatar`) and taking any photo
//! away (`DELETE /me/avatar`).
//!
//! The apps send the square they cropped; the API decodes it, scales it to
//! [`SIDE`] and encodes it as WebP itself, because neither WebKit nor iOS can
//! encode WebP. That also drops the metadata (such as where it was taken).
//!
//! The photo is one of the person's files: it takes space from their quota
//! and shows in their gallery. Its row in `files` and the account's link to it
//! always change in the same transaction, and the bytes are erased only after
//! it, so an account never points to a file that is gone.

use super::*;
use crate::entities::file;
use axum::{body::Bytes, extract::rejection::BytesRejection};
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use sea_orm::{DatabaseTransaction, QuerySelect};
use std::io::Cursor;

/// `users.avatar_source` of a photo sent here.
pub(crate) const UPLOAD: &str = "upload";
/// `users.avatar_source` after the person removed their photo: signing in with
/// Google must not bring it back. The apps see null.
pub(crate) const NONE: &str = "none";

/// Largest image received; the apps already send a small square.
pub(crate) const MAX_BYTES: usize = 2 * 1024 * 1024;
const NAME: &str = "avatar.webp";
const KIND: &str = "image/webp";
const SIDE: u32 = 256;
const QUALITY: f32 = 82.0;
/// Limits of the decoded image: a tiny file can expand to gigabytes.
const MAX_SIDE: u32 = 4096;
const MAX_DECODED_BYTES: u64 = 96 * 1024 * 1024;
/// Images decoded at the same time, each up to [`MAX_DECODED_BYTES`].
static DECODING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

fn too_large() -> ApiError {
    ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        "A foto passa do limite de 2 MB.".into(),
    )
}

fn unreadable() -> ApiError {
    ApiError::bad("Não foi possível ler esta imagem. Escolha outra foto.")
}

/// The format, from the bytes and not from what the request says.
fn format(bytes: &[u8]) -> ApiResult<ImageFormat> {
    match files::check(NAME, bytes)?.0 {
        "image/png" => Ok(ImageFormat::Png),
        "image/jpeg" => Ok(ImageFormat::Jpeg),
        "image/webp" => Ok(ImageFormat::WebP),
        _ => Err(ApiError(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Envie uma foto em PNG, JPEG ou WebP.".into(),
        )),
    }
}

/// The photo as it is kept: upright, [`SIDE`] pixels square, in WebP.
fn convert(format: ImageFormat, bytes: &[u8]) -> ApiResult<Vec<u8>> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| unreadable())?;
    let orientation = decoder.orientation().map_err(|_| unreadable())?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| unreadable())?;
    image.apply_orientation(orientation);
    let image = image
        .resize_to_fill(SIDE, SIDE, FilterType::Lanczos3)
        .into_rgba8();
    let encoded = webp::Encoder::from_rgba(image.as_raw(), SIDE, SIDE)
        .encode_simple(false, QUALITY)
        .map_err(|e| ApiError::internal(format!("WebP: {e:?}")))?;
    Ok(encoded.to_vec())
}

/// Lets go of the photo the person sent, if that is what they use, before the
/// account gets another one in the same transaction. Pass what it returns to
/// [`erase`] after the commit.
pub(crate) async fn release(
    tx: &DatabaseTransaction,
    user: Uuid,
) -> ApiResult<Option<file::Model>> {
    let row = user::Entity::find_by_id(user)
        .lock_exclusive()
        .one(tx)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    let Some(id) = sent(row.avatar_source.as_deref(), row.avatar_url.as_deref()) else {
        return Ok(None);
    };
    files::detach(tx, id).await
}

/// Erases the bytes of a photo released by a transaction that went through.
pub(crate) async fn erase(state: &AppState, released: Option<file::Model>) {
    if let Some(file) = released {
        files::erase(state, file.id, &file.storage).await;
    }
}

/// The file of a photo the person sent; `None` for any other photo.
fn sent(source: Option<&str>, url: Option<&str>) -> Option<Uuid> {
    (source == Some(UPLOAD))
        .then(|| url.and_then(files::stored_id))
        .flatten()
}

/// The space the person's photo takes; `None` when it isn't one they sent.
pub(crate) async fn bytes(db: &DatabaseConnection, user: &UserView) -> ApiResult<Option<i64>> {
    let Some(id) = sent(user.avatar_source.as_deref(), user.avatar.as_deref()) else {
        return Ok(None);
    };
    Ok(file::Entity::find_by_id(id).one(db).await?.map(|f| f.size))
}

/// `PUT /me/avatar` with the cropped image as the body.
pub(crate) async fn upload(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<OwnUserView>> {
    let bytes = body.map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            too_large()
        } else {
            ApiError::bad("Não foi possível receber a foto.")
        }
    })?;
    if bytes.len() > MAX_BYTES {
        return Err(too_large());
    }
    let format = format(&bytes)?;
    let photo = {
        let _permit = DECODING.acquire().await.map_err(ApiError::internal)?;
        tokio::task::spawn_blocking(move || convert(format, &bytes))
            .await
            .map_err(ApiError::internal)??
    };

    let quota = files::quota(&state, &user).await?;
    let tx = state.db.begin().await?;
    files::lock_space(&tx, user.id).await?;
    // The photo being replaced gives its space back.
    let current = user::Entity::find_by_id(user.id)
        .one(&tx)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    let freed = match sent(
        current.avatar_source.as_deref(),
        current.avatar_url.as_deref(),
    ) {
        Some(id) => file::Entity::find_by_id(id)
            .one(&tx)
            .await?
            .map_or(0, |f| f.size.max(0) as u64),
        None => 0,
    };
    let used = files::used(&tx, user.id).await?.saturating_sub(freed);
    if used + photo.len() as u64 > quota {
        return Err(files::no_space(quota));
    }

    let id = Uuid::new_v4();
    let size = photo.len() as i64;
    let storage = files::write(&state, id, KIND, photo).await?;
    let saved = async {
        file::ActiveModel {
            id: Set(id),
            name: Set(NAME.into()),
            content_type: Set(KIND.into()),
            size: Set(size),
            created_at: Set(Utc::now()),
            owner_id: Set(Some(user.id)),
            storage: Set(storage.into()),
            width: Set(Some(SIDE as i32)),
            height: Set(Some(SIDE as i32)),
        }
        .insert(&tx)
        .await?;
        set(&tx, user.id, Some(files::url(id, NAME)), UPLOAD).await
    }
    .await;
    let (row, released) = match saved {
        Ok(saved) => saved,
        Err(error) => {
            files::erase(&state, id, storage).await;
            return Err(error);
        }
    };
    tx.commit().await?;
    erase(&state, released).await;
    finish(&state, row).await
}

/// `DELETE /me/avatar`: back to the initials, wherever the photo came from.
pub(crate) async fn remove(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<OwnUserView>> {
    let tx = state.db.begin().await?;
    let (row, released) = set(&tx, user.id, None, NONE).await?;
    tx.commit().await?;
    erase(&state, released).await;
    finish(&state, row).await
}

async fn set(
    tx: &DatabaseTransaction,
    user: Uuid,
    url: Option<String>,
    source: &str,
) -> ApiResult<(user::Model, Option<file::Model>)> {
    let released = release(tx, user).await?;
    let row = user::ActiveModel {
        id: Set(user),
        avatar_url: Set(url),
        avatar_source: Set(Some(source.into())),
        avatar_still: Set(None),
        ..Default::default()
    }
    .update(tx)
    .await?;
    Ok((row, released))
}

async fn finish(state: &AppState, row: user::Model) -> ApiResult<Json<OwnUserView>> {
    let view = UserView::from(row);
    profile::broadcast(state, &view).await?;
    Ok(Json(OwnUserView::load(state, view).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
        }))
        .write_to(&mut out, format)
        .unwrap();
        out.into_inner()
    }

    #[test]
    fn photos_become_small_square_webps() {
        for (kind, width, height) in [
            (ImageFormat::Png, 512, 512),
            (ImageFormat::Jpeg, 640, 480),
            (ImageFormat::WebP, 100, 100),
        ] {
            let bytes = encoded(width, height, kind);
            assert_eq!(format(&bytes).unwrap(), kind);
            let photo = convert(kind, &bytes).unwrap();
            assert_eq!(format(&photo).unwrap(), ImageFormat::WebP);
            assert!(photo.len() < 60 * 1024, "{}", photo.len());
            let image = image::load_from_memory(&photo).unwrap();
            assert_eq!((image.width(), image.height()), (SIDE, SIDE));
        }
    }

    #[test]
    fn metadata_is_dropped() {
        let mut jpeg = encoded(64, 64, ImageFormat::Jpeg);
        let secret = b"GPS -23.55,-46.63";
        let mut comment = vec![0xff, 0xfe, 0, (secret.len() + 2) as u8];
        comment.extend_from_slice(secret);
        jpeg.splice(2..2, comment);
        let photo = convert(ImageFormat::Jpeg, &jpeg).unwrap();
        assert!(!photo.windows(3).any(|w| w == b"GPS"));
    }

    #[test]
    fn other_files_and_broken_or_huge_images_are_refused() {
        assert_eq!(
            format(b"GIF89a\x10\x00\x20\x00").unwrap_err().0,
            StatusCode::UNSUPPORTED_MEDIA_TYPE
        );
        assert_eq!(
            format(b"hello").unwrap_err().0,
            StatusCode::UNSUPPORTED_MEDIA_TYPE
        );
        assert!(format(b"").is_err());
        assert!(format(b"MZ\x90\x00").is_err());
        let png = encoded(64, 64, ImageFormat::Png);
        assert_eq!(
            convert(ImageFormat::Png, &png[..60]).unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        let wide = encoded(MAX_SIDE + 1, 1, ImageFormat::Png);
        assert!(convert(ImageFormat::Png, &wide).is_err());
    }

    #[test]
    fn only_sent_photos_have_a_file() {
        let id = Uuid::new_v4();
        let url = files::url(id, NAME);
        assert_eq!(sent(Some(UPLOAD), Some(&url)), Some(id));
        assert_eq!(sent(Some("gif"), Some(&url)), None);
        assert_eq!(sent(Some(UPLOAD), None), None);
        assert_eq!(sent(None, None), None);
    }
}
