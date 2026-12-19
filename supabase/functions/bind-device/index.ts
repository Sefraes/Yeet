import { verifyDevice } from "./proof.mjs";

Deno.serve(async (req:Request) => {
  const deny = (status:number) => Response.json({error:"device_denied"},{status});
  if (req.method !== "POST") return deny(405);
  const authorization=req.headers.get("authorization");
  if (!authorization?.startsWith("Bearer ")) return deny(401);
  const url=Deno.env.get("SUPABASE_URL");
  const secret = JSON.parse(Deno.env.get("SUPABASE_SECRET_KEYS") || "{}").default || Deno.env.get("SUPABASE_SERVICE_ROLE_KEY");
  if(!url || !secret) return deny(503);
  try {
    const auth=await fetch(url+"/auth/v1/user",{headers:{apikey:secret, authorization}});
    if(!auth.ok) return deny(401);
    const user=await auth.json();
    if(!user.id || !user.email_confirmed_at || user.is_anonymous) return deny(403);
    const raw=await req.text();
    if(raw.length>1024) return deny(413);
    const body=JSON.parse(raw);
    if(!await verifyDevice(user.id,body)) return deny(403);
    const headers=new Headers({apikey:secret,"content-type":"application/json"});
    if(!secret.startsWith("sb_secret_")) headers.set("authorization","Bearer "+secret);
    const res=await fetch(url+"/rest/v1/rpc/yeet_bind",{
      method:"POST", headers, body:JSON.stringify({uid:user.id,device:body.endpoint})
    });
    if(!res.ok) return deny(res.status===409?409:503);
    return Response.json({bound:true});
  } catch {return deny(400)}
});
