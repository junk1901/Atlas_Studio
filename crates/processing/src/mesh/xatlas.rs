//! 겉면을 펼쳐 한 장에 놓는 C++ 라이브러리 xatlas와 잇는다.
//!
//! 이 프로젝트에서 unsafe를 쓰는 곳은 여기뿐이다. C++에는 길이를 확인한 자리만 넘긴다.
#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    marker::{PhantomData, PhantomPinned},
};

use studio_core::{AppError, ErrorCode, Result};

#[repr(C)]
struct Raw {
    _data: [u8; 0],
    _not_ours: PhantomData<(*mut u8, PhantomPinned)>,
}

type Going = extern "C" fn(*mut c_void, i32, i32) -> bool;

unsafe extern "C" {
    fn studio_uv_new(going: Going, user: *mut c_void) -> *mut Raw;
    fn studio_uv_free(b: *mut Raw);
    fn studio_uv_add(
        b: *mut Raw,
        points: *const f32,
        count: u32,
        ids: *const u32,
        id_count: u32,
    ) -> bool;
    fn studio_uv_charts(b: *mut Raw);
    fn studio_uv_pack(b: *mut Raw, side: u32, gap: u32, texels: *mut f32) -> u32;
    fn studio_uv_pieces(b: *const Raw) -> u32;
    fn studio_uv_size(b: *const Raw, mesh: u32, vertices: *mut u32, ids: *mut u32);
    fn studio_uv_read(b: *const Raw, mesh: u32, uv: *mut f32, from: *mut u32, ids: *mut u32);
}

/// 계속해도 되는지 묻는 함수. xatlas가 여러 스레드에서 부른다.
pub(super) type Ask<'a> = &'a (dyn Fn() -> bool + Sync);

extern "C" fn ask(user: *mut c_void, _: i32, _: i32) -> bool {
    // SAFETY: `lay_out`이 넘긴 `Ask`의 자리이고, xatlas를 지울 때까지 살아 있다.
    unsafe { (*user.cast::<Ask<'_>>().cast_const())() }
}

struct Atlas(*mut Raw);

impl Drop for Atlas {
    fn drop(&mut self) {
        // SAFETY: `studio_uv_new`가 준 것이고 한 번만 지운다.
        unsafe { studio_uv_free(self.0) }
    }
}

/// 펼친 메시 하나. 이음매에서 정점이 나뉘어 늘어난다.
pub(super) struct Laid {
    /// 새 정점마다 0~1 사이의 자리.
    pub uv: Vec<[f32; 2]>,
    /// 새 정점마다 처음의 정점 번호.
    pub from: Vec<u32>,
    pub ids: Vec<u32>,
}

/// 메시들을 `side`×`side` 한 장에 `gap`칸씩 띄워 펼친다. 조각의 수도 준다. 멈추라고 하면 `Cancelled`다.
pub(super) fn lay_out(
    meshes: &[(Vec<[f32; 3]>, &[u32])],
    side: u32,
    gap: u32,
    mut going: Ask<'_>,
) -> Result<(Vec<Laid>, u32)> {
    let stop = |going: Ask<'_>| match going() {
        true => Ok(()),
        false => Err(AppError::new(ErrorCode::Cancelled)),
    };
    let size = |n: usize| u32::try_from(n).map_err(|_| AppError::new(ErrorCode::LimitExceeded));
    let ask_again = going;
    // SAFETY: `going`은 `atlas`보다 오래 산다.
    let atlas = Atlas(unsafe { studio_uv_new(ask, (&raw mut going).cast()) });
    for (points, ids) in meshes {
        let (count, id_count) = (size(points.len())?, size(ids.len())?);
        // SAFETY: 길이를 함께 넘기고, xatlas는 번호가 `count`보다 작은지 확인한 뒤 자기 자리에 옮겨 담는다.
        let added = unsafe {
            studio_uv_add(
                atlas.0,
                points.as_flattened().as_ptr(),
                count,
                ids.as_ptr(),
                id_count,
            )
        };
        if !added {
            return Err(ErrorCode::Internal.into());
        }
    }
    // SAFETY: 아래는 모두 살아 있는 `atlas`에 차례대로 하는 일이다. 멈추면 결과를 읽지 않는다.
    unsafe { studio_uv_charts(atlas.0) };
    stop(ask_again)?;
    // 처음에는 어림한 크기로 놓아 본다. 넘치거나 남은 만큼 크기를 고쳐 다시 놓고, 놓은 크기로 나눈다.
    let (mut texels, mut wide) = (0.0, side);
    for _ in 0..2 {
        texels *= side as f32 / wide.max(1) as f32;
        wide = unsafe { studio_uv_pack(atlas.0, side, gap, &raw mut texels) };
        stop(ask_again)?;
    }
    if wide == 0 {
        return Err(ErrorCode::Internal.into());
    }
    let laid = (0..size(meshes.len())?).map(|i| {
        let (mut vertices, mut count) = (0, 0);
        // SAFETY: `i`는 넣은 메시의 번호다. 알려 준 길이만큼 자리를 만든 뒤에 받는다.
        unsafe {
            studio_uv_size(atlas.0, i, &raw mut vertices, &raw mut count);
            let mut laid = Laid {
                uv: vec![[0.0; 2]; vertices as usize],
                from: vec![0; vertices as usize],
                ids: vec![0; count as usize],
            };
            studio_uv_read(
                atlas.0,
                i,
                laid.uv.as_flattened_mut().as_mut_ptr(),
                laid.from.as_mut_ptr(),
                laid.ids.as_mut_ptr(),
            );
            laid.uv.iter_mut().flatten().for_each(|v| *v /= wide as f32);
            laid
        }
    });
    let laid = laid.collect();
    // SAFETY: 위와 같다.
    Ok((laid, unsafe { studio_uv_pieces(atlas.0) }))
}
