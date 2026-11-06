use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{parse_macro_input, ItemFn, LitStr, Visibility};

fn expand_route(method: &str, attr: TokenStream, item: TokenStream) -> TokenStream {
    let path = parse_macro_input!(attr as LitStr);
    let input_fn = parse_macro_input!(item as ItemFn);

    let fn_name = input_fn.sig.ident.clone();
    let fn_vis = input_fn.vis.clone();
    let inner_fn_name = format_ident!("__inner_{}", fn_name);
    let method_ident = format_ident!("{}", method);

    let mut inner_fn = input_fn;
    inner_fn.sig.ident = inner_fn_name.clone();
    inner_fn.vis = Visibility::Inherited;

    let expanded = quote! {
        #inner_fn

        #fn_vis fn #fn_name() -> axum::Router {
            axum::Router::new().route(#path, axum::routing::#method_ident(#inner_fn_name))
        }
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
