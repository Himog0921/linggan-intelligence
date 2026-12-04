import { SelectField, type SelectOption } from '../../../../shared/SelectField';

/** Inspector adapter: shared M2 control, optional GET-form field owned by the caller. */
export function InspectorSelect({label,value,onChange,options,name,compact}:{
  label:string;value:string;onChange:(value:string)=>void;options:readonly SelectOption<string>[];name?:string;compact?:boolean;
}){
  return <><SelectField label={label} value={value} options={options} onChange={onChange} compact={compact}/>
    {name&&<input type="hidden" name={name} value={value}/>}</>;
}
