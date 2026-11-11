use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{
    parse_macro_input, FnArg, GenericArgument, ItemFn, LitStr, PathArguments, Type, Visibility,
};

fn state_type(input_fn: &ItemFn) -> Option<Type> {
    input_fn.sig.inputs.iter().find_map(|arg| {
        // 过滤掉 self 参数
        let FnArg::Typed(pat_type) = arg else {
            return None;
        };
        // 检查参数类型是否是路径类型
        let Type::Path(type_path) = &*pat_type.ty else {
            return None;
        };
        // 获取类型路径的最后一段
        let segment = type_path.path.segments.last()?;
        if segment.ident != "State" {
            return None;
        }
        // 获取尖括号里的泛型参数
        let PathArguments::AngleBracketed(args) = &segment.arguments else {
            return None;
        };
        // 提取泛型参数里的具体类型
        match args.args.first()? {
            GenericArgument::Type(ty) => Some(ty.clone()),
            _ => None,
        }
    })
}

fn expand_route(method: &str, attr: TokenStream, item: TokenStream) -> TokenStream {
    let path = parse_macro_input!(attr as LitStr);
    let input_fn = parse_macro_input!(item as ItemFn);

    let fn_name = input_fn.sig.ident.clone();
    let fn_vis = input_fn.vis.clone();
    let inner_fn_name = format_ident!("__inner_{}", fn_name);
    let method_ident = format_ident!("{}", method);
    let state_ty = state_type(&input_fn);

    let mut inner_fn = input_fn;
    inner_fn.sig.ident = inner_fn_name.clone();
    inner_fn.vis = Visibility::Inherited;

    let router_fn = match state_ty {
        Some(state_ty) => quote! {
            #fn_vis fn #fn_name() -> axum::Router<#state_ty> {
                axum::Router::<#state_ty>::new()
                    .route(#path, axum::routing::#method_ident(#inner_fn_name))
            }
        },
        None => quote! {
            #fn_vis fn #fn_name<S>() -> axum::Router<S>
            where
                S: Clone + Send + Sync + 'static,
            {
                axum::Router::new().route(#path, axum::routing::#method_ident(#inner_fn_name))
            }
        },
    };

    let expanded = quote! {
        #inner_fn

        #router_fn
    };

    expanded.into()
}

#[proc_macro_attribute]
pub fn get(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_route("get", attr, item)
}

#[proc_macro_attribute]
pub fn post(attr: TokenStream, item: TokenStream) -> TokenStream {
    expand_route("post", attr, item)
}
